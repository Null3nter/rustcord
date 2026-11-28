use crate::api::rest::RestClient;
use egui;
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

    // tokio-tungstenite 0.24: pass &str / String, not url::Url
    let (ws_stream, _) = connect_async(url.as_str()).await?;
    let (mut write, mut read) = ws_stream.split();

    let mut inflater = Decompress::new(true);
    let mut inflate_buf: Vec<u8> = Vec::with_capacity(64 * 1024);

    let (hb_tx, mut hb_rx) = mpsc::unbounded_channel::<()>();
    let mut heartbeat_interval_ms: u64 = 41250;
    let mut sequence: Option<u64> = state.read().sequence;
    let mut session_id = state.read().session_id.clone();
    let token = state.read().token.clone();

    // Identify or Resume
    let identify = if let (Some(sid), Some(seq)) = (session_id.clone(), sequence) {
        json!({
            "op": 6,
            "d": {
                "token": token,
                "session_id": sid,
                "seq": seq
            }
        })
    } else {
        json!({
            "op": 2,
            "d": {
                "token": token,
                "properties": {
                    "os": std::env::consts::OS,
                    "browser": "rustcord",
                    "device": "rustcord"
                },
                "compress": false,
                "intents": 53608447
            }
        })
    };

    let mut identified = false;

    loop {
        tokio::select! {
            msg = read.next() => {
                let Some(msg) = msg else { break; };
                let msg = msg?;
                match msg {
                    WsMessage::Binary(data) => {
                        inflate_buf.extend_from_slice(&data);
                        // Z_SYNC_FLUSH trailer
                        if data.len() >= 4 && data[data.len()-4..] == [0x00, 0x00, 0xff, 0xff] {
                            let mut out = Vec::with_capacity(64 * 1024);
                            let _ = inflater.decompress_vec(&inflate_buf, &mut out, flate2::FlushDecompress::Sync);
                            inflate_buf.clear();
                            if let Ok(text) = std::str::from_utf8(&out) {
                                handle_payload(text, &state, &ctx_handle, &mut write, &mut sequence, &mut session_id, &mut heartbeat_interval_ms, &hb_tx, &mut identified, &identify).await?;
                            }
                        }
                    }
                    WsMessage::Text(text) => {
                        handle_payload(&text, &state, &ctx_handle, &mut write, &mut sequence, &mut session_id, &mut heartbeat_interval_ms, &hb_tx, &mut identified, &identify).await?;
                    }
                    WsMessage::Close(_) => break,
                    _ => {}
                }
            }
            _ = hb_rx.recv() => {
                let hb = json!({"op": 1, "d": sequence});
                write.send(WsMessage::Text(hb.to_string().into())).await?;
            }
        }
    }
    Ok(())
}

async fn handle_payload(
    text: &str,
    state: &Arc<RwLock<AppState>>,
    ctx_handle: &Arc<Mutex<Option<egui::Context>>>,
    write: &mut (impl SinkExt<WsMessage> + Unpin),
    sequence: &mut Option<u64>,
    session_id: &mut Option<String>,
    heartbeat_interval_ms: &mut u64,
    hb_tx: &mpsc::UnboundedSender<()>,
    identified: &mut bool,
    identify: &Value,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>>
where
    <(impl SinkExt<WsMessage> + Unpin) as futures_util::Sink<WsMessage>>::Error: std::error::Error + Send + Sync + 'static,
{
    let v: Value = serde_json::from_str(text)?;
    if let Some(s) = v["s"].as_u64() {
        *sequence = Some(s);
        state.write().sequence = Some(s);
    }
    let op = v["op"].as_i64().unwrap_or(-1);
    match op {
        10 => { // Hello
            *heartbeat_interval_ms = v["d"]["heartbeat_interval"].as_u64().unwrap_or(41250);
            let interval = *heartbeat_interval_ms;
            let tx = hb_tx.clone();
            tokio::spawn(async move {
                // jitter
                tokio::time::sleep(Duration::from_millis(interval / 2)).await;
                loop {
                    let _ = tx.send(());
                    tokio::time::sleep(Duration::from_millis(interval)).await;
                }
            });
            if !*identified {
                write.send(WsMessage::Text(identify.to_string().into())).await?;
                *identified = true;
            }
        }
        0 => { // Dispatch
            let t = v["t"].as_str().unwrap_or("");
            let d = &v["d"];
            match t {
                "READY" => {
                    let mut s = state.write();
                    s.connected = true;
                    s.status = "Connected".into();
                    if let Some(sid) = d["session_id"].as_str() {
                        s.session_id = Some(sid.to_string());
                        *session_id = Some(sid.to_string());
                    }
                    if let Some(url) = d["resume_gateway_url"].as_str() {
                        s.resume_gateway_url = Some(format!("{url}/?v=10&encoding=json&compress=zlib-stream"));
                    }
                    if let Ok(user) = serde_json::from_value::<User>(d["user"].clone()) {
                        s.user = Some(user);
                    }
                    if let Ok(pcs) = serde_json::from_value::<Vec<PrivateChannel>>(d["private_channels"].clone()) {
                        s.private_channels = pcs;
                    }
                    if let Some(guilds) = d["guilds"].as_array() {
                        s.guilds.clear();
                        for g in guilds {
                            if let Ok(mut guild) = serde_json::from_value::<Guild>(g.clone()) {
                                if guild.channels.is_empty() {
                                    // channels may arrive later via GUILD_CREATE
                                }
                                s.guilds.push(guild);
                            }
                        }
                    }
                    drop(s);
                    request_repaint(ctx_handle);
                }
                "GUILD_CREATE" => {
                    if let Ok(guild) = serde_json::from_value::<Guild>(d.clone()) {
                        let mut s = state.write();
                        if let Some(existing) = s.guilds.iter_mut().find(|g| g.id == guild.id) {
                            *existing = guild;
                        } else {
                            s.guilds.push(guild);
                        }
                        drop(s);
                        request_repaint(ctx_handle);
                    }
                }
                "MESSAGE_CREATE" | "MESSAGE_UPDATE" => {
                    if let Ok(msg) = serde_json::from_value::<Message>(d.clone()) {
                        let mut s = state.write();
                        let entry = s.messages.entry(msg.channel_id.clone()).or_default();
                        if let Some(pos) = entry.iter().position(|m| m.id == msg.id) {
                            entry[pos] = msg;
                        } else {
                            entry.push(msg);
                        }
                        drop(s);
                        request_repaint(ctx_handle);
                    }
                }
                "MESSAGE_DELETE" => {
                    if let (Some(cid), Some(mid)) = (d["channel_id"].as_str(), d["id"].as_str()) {
                        let mut s = state.write();
                        if let Some(entry) = s.messages.get_mut(cid) {
                            entry.retain(|m| m.id != mid);
                        }
                        drop(s);
                        request_repaint(ctx_handle);
                    }
                }
                "TYPING_START" => {
                    if let (Some(cid), Some(uid)) = (d["channel_id"].as_str(), d["user_id"].as_str()) {
                        let mut s = state.write();
                        s.typing.push(TypingIndicator {
                            channel_id: cid.into(),
                            user_id: uid.into(),
                            timestamp: chrono::Utc::now(),
                        });
                        drop(s);
                        request_repaint(ctx_handle);
                    }
                }
                _ => {}
            }
        }
        7 => { // Reconnect
            return Err("server requested reconnect".into());
        }
        9 => { // Invalid session
            state.write().session_id = None;
            state.write().sequence = None;
            return Err("invalid session".into());
        }
        11 => {} // Heartbeat ACK
        _ => {}
    }
    Ok(())
}

fn request_repaint(ctx_handle: &Arc<Mutex<Option<egui::Context>>>) {
    if let Some(ctx) = ctx_handle.lock().as_ref() {
        ctx.request_repaint();
    }
}

pub async fn load_channel_history(
    state: Arc<RwLock<AppState>>,
    channel_id: String,
    before: Option<String>,
) {
    let token = state.read().token.clone();
    let client = RestClient::new(&token);
    match client.get_messages(&channel_id, before.as_deref(), 50).await {
        Ok(msgs) => {
            let mut s = state.write();
            let entry = s.messages.entry(channel_id).or_default();
            for m in msgs.into_iter().rev() {
                if !entry.iter().any(|e| e.id == m.id) {
                    entry.insert(0, m);
                }
            }
        }
        Err(e) => log::warn!("history load failed: {e}"),
    }
}

pub async fn send_message(
    state: Arc<RwLock<AppState>>,
    channel_id: String,
    content: String,
) {
    let token = state.read().token.clone();
    let client = RestClient::new(&token);
    let nonce = uuid::Uuid::new_v4().to_string();
    // Optimistic
    {
        let mut s = state.write();
        let author = s.user.clone().unwrap_or(User {
            id: "0".into(),
            username: "You".into(),
            discriminator: None,
            global_name: None,
            avatar: None,
            bot: None,
        });
        s.messages.entry(channel_id.clone()).or_default().push(Message {
            id: format!("pending-{nonce}"),
            channel_id: channel_id.clone(),
            author,
            content: content.clone(),
            timestamp: chrono::Utc::now(),
            edited_timestamp: None,
            attachments: vec![],
            pending: true,
            nonce: Some(nonce.clone()),
        });
    }
    match client.send_message(&channel_id, &content, Some(&nonce)).await {
        Ok(msg) => {
            let mut s = state.write();
            if let Some(entry) = s.messages.get_mut(&channel_id) {
                if let Some(pos) = entry.iter().position(|m| m.nonce.as_deref() == Some(&nonce)) {
                    entry[pos] = msg;
                } else {
                    entry.push(msg);
                }
            }
        }
        Err(e) => {
            log::warn!("send failed: {e}");
            let mut s = state.write();
            if let Some(entry) = s.messages.get_mut(&channel_id) {
                entry.retain(|m| m.nonce.as_deref() != Some(&nonce));
            }
        }
    }
}
