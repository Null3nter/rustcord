use crate::api::rest::RestClient;
use crate::state::{
    AppState, Channel, Guild, Message, PrivateChannel, TypingIndicator, User,
};
use flate2::Decompress;
use futures_util::{SinkExt, StreamExt};
use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMessage};
use url::Url;

const GATEWAY_URL: &str =
    "wss://gateway.discord.gg/?v=10&encoding=json&compress=zlib-stream";

pub async fn run_gateway(
    state: Arc<RwLock<AppState>>,
    ctx_handle: Arc<Mutex<Option<egui::Context>>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    loop {
        match connect_and_run(Arc::clone(&state), Arc::clone(&ctx_handle)).await {
            Ok(()) => {
                log::info!("Gateway closed cleanly, reconnecting…");
            }
            Err(e) => {
                log::error!("Gateway error: {e}. Reconnecting in 5s…");
                {
                    let mut s = state.write();
                    s.connected = false;
                    s.status = format!("Disconnected: {e}");
                }
                request_repaint(&ctx_handle);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

async fn connect_and_run(
    state: Arc<RwLock<AppState>>,
    ctx_handle: Arc<Mutex<Option<egui::Context>>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let url = {
        let s = state.read();
        s.resume_gateway_url
            .clone()
            .unwrap_or_else(|| GATEWAY_URL.to_string())
    };

    let (ws_stream, _) = connect_async(Url::parse(&url)?).await?;
    let (mut write, mut read) = ws_stream.split();

    // Single persistent zlib context for the entire connection
    let mut inflater = Decompress::new(true);
    let mut inflate_buf: Vec<u8> = Vec::with_capacity(64 * 1024);

    // Heartbeat channel
    let (hb_tx, mut hb_rx) = mpsc::unbounded_channel::<Option<u64>>();

    let mut heartbeat_task = None;
    let mut identified = false;

    while let Some(msg) = read.next().await {
        let msg = msg?;

        let payload: Value = match msg {
            WsMessage::Binary(data) => {
                // Append to continuous zlib stream
                inflate_buf.extend_from_slice(&data);

                // Check for Z_SYNC_FLUSH suffix 00 00 ff ff
                if inflate_buf.len() >= 4
                    && inflate_buf[inflate_buf.len() - 4..] == [0x00, 0x00, 0xff, 0xff]
                {
                    let mut decompressed = Vec::with_capacity(inflate_buf.len() * 2);
                    inflater.decompress_vec(
                        &inflate_buf,
                        &mut decompressed,
                        flate2::FlushDecompress::Sync,
                    )?;
                    inflate_buf.clear();

                    serde_json::from_slice(&decompressed)?
                } else {
                    continue; // wait for more data / flush
                }
            }
            WsMessage::Text(text) => serde_json::from_str(&text)?,
            WsMessage::Close(_) => break,
            _ => continue,
        };

        let op = payload["op"].as_u64().unwrap_or(u64::MAX);
        let s = payload["s"].as_u64();

        if let Some(seq) = s {
            state.write().sequence = Some(seq);
        }

        match op {
            10 => {
                // Hello
                let interval = payload["d"]["heartbeat_interval"]
                    .as_u64()
                    .unwrap_or(41250);
                log::info!("Hello received, heartbeat interval = {interval} ms");

                // Spawn independent heartbeat task with initial jitter
                let jitter = (interval as f64 * 0.1 * rand_f64()) as u64;
                let hb_tx2 = hb_tx.clone();
                let state_hb = Arc::clone(&state);
                heartbeat_task = Some(tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(jitter)).await;
                    loop {
                        let seq = state_hb.read().sequence;
                        let _ = hb_tx2.send(seq);
                        tokio::time::sleep(Duration::from_millis(interval)).await;
                    }
                }));

                // Identify or Resume
                let identify_or_resume = {
                    let s = state.read();
                    if let (Some(session_id), Some(seq)) = (&s.session_id, s.sequence) {
                        json!({
                            "op": 6,
                            "d": {
                                "token": s.token,
                                "session_id": session_id,
                                "seq": seq
                            }
                        })
                    } else {
                        json!({
                            "op": 2,
                            "d": {
                                "token": s.token,
                                "capabilities": 16381,
                                "properties": {
                                    "os": "Windows",
                                    "browser": "Chrome",
                                    "device": "",
                                    "system_locale": "en-US",
                                    "browser_user_agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                                    "browser_version": "131.0.0.0",
                                    "os_version": "10",
                                    "referrer": "",
                                    "referring_domain": "",
                                    "referrer_current": "",
                                    "referring_domain_current": "",
                                    "release_channel": "stable",
                                    "client_build_number": 350000,
                                    "client_event_source": null
                                },
                                "presence": {
                                    "status": "online",
                                    "since": 0,
                                    "activities": [],
                                    "afk": false
                                },
                                "compress": false,
                                "client_state": {
                                    "guild_versions": {}
                                }
                            }
                        })
                    }
                };

                write
                    .send(WsMessage::Text(identify_or_resume.to_string().into()))
                    .await?;
                identified = true;
            }
            11 => {
                // Heartbeat ACK
                log::trace!("Heartbeat ACK");
            }
            7 => {
                // Reconnect
                log::info!("Received Reconnect opcode");
                break;
            }
            9 => {
                // Invalid Session
                let resumable = payload["d"].as_bool().unwrap_or(false);
                log::warn!("Invalid Session (resumable={resumable})");
                if !resumable {
                    let mut s = state.write();
                    s.session_id = None;
                    s.sequence = None;
                }
                break;
            }
            0 => {
                // Dispatch
                let t = payload["t"].as_str().unwrap_or("");
                let d = &payload["d"];
                handle_dispatch(t, d, &state, &ctx_handle).await;
            }
            _ => {
                log::debug!("Unhandled opcode {op}");
            }
        }

        // Drain any pending heartbeats
        while let Ok(seq) = hb_rx.try_recv() {
            let hb = json!({
                "op": 1,
                "d": seq
            });
            write.send(WsMessage::Text(hb.to_string().into())).await?;
        }
    }

    if let Some(task) = heartbeat_task {
        task.abort();
    }

    Ok(())
}

async fn handle_dispatch(
    event: &str,
    d: &Value,
    state: &Arc<RwLock<AppState>>,
    ctx_handle: &Arc<Mutex<Option<egui::Context>>>,
) {
    match event {
        "READY" => {
            log::info!("READY received");
            let mut s = state.write();

            if let Some(user) = d.get("user") {
                if let Ok(u) = serde_json::from_value::<User>(user.clone()) {
                    s.user = Some(u);
                }
            }

            s.session_id = d["session_id"].as_str().map(str::to_string);
            s.resume_gateway_url = d["resume_gateway_url"].as_str().map(|u| {
                // Ensure query params
                if u.contains('?') {
                    format!("{u}&encoding=json&compress=zlib-stream")
                } else {
                    format!("{u}/?v=10&encoding=json&compress=zlib-stream")
                }
            });

            // Private channels (DMs + Group DMs)
            if let Some(arr) = d["private_channels"].as_array() {
                s.private_channels.clear();
                for pc in arr {
                    if let Ok(ch) = serde_json::from_value::<PrivateChannel>(pc.clone()) {
                        s.private_channels.push(ch);
                    }
                }
                // Sort by last_message_id descending (newer first)
                s.private_channels.sort_by(|a, b| {
                    b.last_message_id
                        .cmp(&a.last_message_id)
                });
            }

            // Guilds (partial in READY for large guilds; full channel list often present)
            if let Some(arr) = d["guilds"].as_array() {
                s.guilds.clear();
                for g in arr {
                    let id = g["id"].as_str().unwrap_or("").to_string();
                    let name = g["name"].as_str().unwrap_or("Unknown").to_string();
                    let icon = g["icon"].as_str().map(str::to_string);
                    let owner_id = g["owner_id"].as_str().map(str::to_string);

                    let mut channels = Vec::new();
                    if let Some(ch_arr) = g["channels"].as_array() {
                        for c in ch_arr {
                            if let Ok(ch) = serde_json::from_value::<Channel>(c.clone()) {
                                channels.push(ch);
                            }
                        }
                    }
                    channels.sort_by_key(|c| c.position.unwrap_or(0));

                    s.guilds.push(Guild {
                        id,
                        name,
                        icon,
                        owner_id,
                        channels,
                    });
                }
            }

            s.connected = true;
            s.status = "Connected".into();
            drop(s);
            request_repaint(ctx_handle);
        }
        "MESSAGE_CREATE" | "MESSAGE_UPDATE" => {
            if let Ok(mut msg) = serde_json::from_value::<Message>(d.clone()) {
                msg.pending = false;
                let channel_id = msg.channel_id.clone();
                let mut s = state.write();

                let list = s.messages.entry(channel_id.clone()).or_default();

                if event == "MESSAGE_UPDATE" {
                    if let Some(existing) = list.iter_mut().find(|m| m.id == msg.id) {
                        *existing = msg;
                    }
                } else {
                    // Remove any optimistic pending message with matching nonce
                    if let Some(nonce) = &msg.nonce {
                        list.retain(|m| m.nonce.as_deref() != Some(nonce));
                    }
                    list.push(msg);
                }

                // Keep a reasonable history window
                if list.len() > 200 {
                    let drain = list.len() - 200;
                    list.drain(0..drain);
                }

                drop(s);
                request_repaint(ctx_handle);
            }
        }
        "MESSAGE_DELETE" => {
            let channel_id = d["channel_id"].as_str().unwrap_or("");
            let id = d["id"].as_str().unwrap_or("");
            let mut s = state.write();
            if let Some(list) = s.messages.get_mut(channel_id) {
                list.retain(|m| m.id != id);
            }
            drop(s);
            request_repaint(ctx_handle);
        }
        "TYPING_START" => {
            let user_id = d["user_id"].as_str().unwrap_or("").to_string();
            let channel_id = d["channel_id"].as_str().unwrap_or("").to_string();
            let expires = chrono::Utc::now() + chrono::Duration::seconds(10);
            let mut s = state.write();
            s.typing.retain(|t| t.user_id != user_id || t.channel_id != channel_id);
            s.typing.push(TypingIndicator {
                user_id,
                channel_id,
                expires_at: expires,
            });
            drop(s);
            request_repaint(ctx_handle);
        }
        "CHANNEL_CREATE" => {
            // New DM / Group DM
            if let Ok(ch) = serde_json::from_value::<PrivateChannel>(d.clone()) {
                let mut s = state.write();
                if !s.private_channels.iter().any(|c| c.id == ch.id) {
                    s.private_channels.insert(0, ch);
                }
                drop(s);
                request_repaint(ctx_handle);
            }
        }
        _ => {
            log::trace!("Unhandled dispatch: {event}");
        }
    }
}

fn request_repaint(ctx_handle: &Arc<Mutex<Option<egui::Context>>>) {
    if let Some(ctx) = ctx_handle.lock().as_ref() {
        ctx.request_repaint();
    }
}

fn rand_f64() -> f64 {
    // Simple non-crypto jitter
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};
    let mut h = DefaultHasher::new();
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        .hash(&mut h);
    (h.finish() % 1000) as f64 / 1000.0
}

/// Helper used by the UI to fetch history when a channel is selected.
pub async fn load_channel_history(
    state: Arc<RwLock<AppState>>,
    channel_id: String,
    before: Option<String>,
) {
    let token = state.read().token.clone();
    let client = RestClient::new(&token);

    match client.get_messages(&channel_id, 50, before.as_deref()).await {
        Ok(msgs) => {
            let mut s = state.write();
            let list = s.messages.entry(channel_id).or_default();
            if before.is_some() {
                // Prepend older messages
                let mut combined = msgs;
                combined.append(list);
                *list = combined;
            } else if list.is_empty() {
                *list = msgs;
            }
        }
        Err(e) => {
            log::error!("Failed to load messages: {e}");
            state.write().status = format!("Failed to load messages: {e}");
        }
    }
}

pub async fn send_message(
    state: Arc<RwLock<AppState>>,
    channel_id: String,
    content: String,
) {
    let (token, nonce, author) = {
        let s = state.read();
        (
            s.token.clone(),
            uuid::Uuid::new_v4().to_string(),
            s.user.clone(),
        )
    };

    // Optimistic pending message
    if let Some(author) = author {
        let pending = Message {
            id: format!("pending-{nonce}"),
            channel_id: channel_id.clone(),
            author,
            content: content.clone(),
            timestamp: chrono::Utc::now(),
            edited_timestamp: None,
            nonce: Some(nonce.clone()),
            referenced_message: None,
            attachments: vec![],
            pending: true,
        };
        state
            .write()
            .messages
            .entry(channel_id.clone())
            .or_default()
            .push(pending);
    }

    let client = RestClient::new(&token);
    match client.send_message(&channel_id, &content, &nonce).await {
        Ok(msg) => {
            // Real MESSAGE_CREATE will replace the pending one via nonce
            log::debug!("Message sent: {}", msg.id);
        }
        Err(e) => {
            log::error!("Send failed: {e}");
            // Remove pending
            let mut s = state.write();
            if let Some(list) = s.messages.get_mut(&channel_id) {
                list.retain(|m| m.nonce.as_deref() != Some(&nonce));
            }
            s.status = format!("Send failed: {e}");
        }
    }
}
