use crate::api::rest::RestClient;
use crate::state::{AppState, Guild, Message, PrivateChannel, TypingIndicator, User};
use egui;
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
    let mut attempt: u32 = 0;
    loop {
        if state.read().logout_requested {
            log::info!("Logout requested — gateway loop stopping.");
            return Ok(());
        }
        match connect_and_run(Arc::clone(&state), Arc::clone(&ctx_handle)).await {
            Ok(()) => {
                log::info!("Gateway closed cleanly, reconnecting…");
                attempt = 0;
            }
            Err(e) => {
                if state.read().logout_requested {
                    log::info!("Logout requested — gateway loop stopping.");
                    return Ok(());
                }
                attempt += 1;
                // Exponential backoff capped at 60s. Discord closes non-browser
                // clients with 4004 (disallowed intent / invalid session), so a
                // tight retry loop here previously left the UI permanently empty.
                let delay = Duration::from_millis((500u64 << attempt.min(6)).min(60_000));
                log::error!("Gateway error: {e}. Reconnecting in {delay:?}…");
                {
                    let mut s = state.write();
                    s.connected = false;
                    s.status = format!("Disconnected: {e}");
                }
                request_repaint(&ctx_handle);
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = wait_for_logout(state.clone()) => {
                        log::info!("Logout requested during backoff — gateway loop stopping.");
                        return Ok(());
                    }
                }
            }
        }
    }
}

async fn wait_for_logout(state: Arc<RwLock<AppState>>) {
    loop {
        if state.read().logout_requested {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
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

    // Fresh identify (not a resume) → drop any close code from the previous session.
    if state.read().session_id.is_none() || state.read().sequence.is_none() {
        if let Some(q) = state.read().close_codes.as_ref() {
            while q.try_recv().is_ok() {}
        }
    }

    let (ws_stream, _) = connect_async(url.as_str()).await?;
    let (mut write, mut read) = ws_stream.split();

    // Channel for reporting Discord close codes to the UI status bar.
    {
        let mut s = state.write();
        if s.close_codes.is_none() {
            let (tx, _rx_keep) = mpsc::unbounded_channel::<u16>();
            // Receiver is stashed in state so poll_close_code can take it.
            s.close_rx = Some(std::sync::Arc::new(parking_lot::Mutex::new(_rx_keep)));
            s.close_codes = Some(std::sync::Arc::new(tx));
        }
    }

    let mut inflater = Decompress::new(true);
    let mut inflate_buf: Vec<u8> = Vec::with_capacity(64 * 1024);

    let (hb_tx, mut hb_rx) = mpsc::unbounded_channel::<()>();
    let mut heartbeat_interval_ms: u64 = 41_250;
    let mut sequence: Option<u64> = state.read().sequence;
    let mut session_id = state.read().session_id.clone();
    let token = state.read().token.clone();

    let identify = if let (Some(sid), Some(seq)) = (session_id.clone(), sequence) {
        json!({"op": 6, "d": {"token": token, "session_id": sid, "seq": seq}})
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
                        if data.len() >= 4 && data[data.len()-4..] == [0x00, 0x00, 0xff, 0xff] {
                            let mut out = Vec::with_capacity(64 * 1024);
                            let _ = inflater.decompress_vec(
                                &inflate_buf,
                                &mut out,
                                flate2::FlushDecompress::Sync,
                            );
                            inflate_buf.clear();
                            if let Ok(text) = std::str::from_utf8(&out) {
                                handle_op(text, &state, &ctx_handle, &mut write, &mut sequence, &mut session_id, &mut heartbeat_interval_ms, &hb_tx, &mut identified, &identify).await?;
                            }
                        }
                    }
                    WsMessage::Text(text) => {
                        handle_op(&text, &state, &ctx_handle, &mut write, &mut sequence, &mut session_id, &mut heartbeat_interval_ms, &hb_tx, &mut identified, &identify).await?;
                    }
                    WsMessage::Close(frame) => {
                        let code = frame
                            .as_ref()
                            .map(|f| f.code.into())
                            .unwrap_or(1006);
                        if let Some(q) = state.read().close_codes.as_ref() {
                            let _ = q.try_send(code);
                        }
                        break;
                    }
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

async fn handle_op(
    text: &str,
    state: &Arc<RwLock<AppState>>,
    ctx_handle: &Arc<Mutex<Option<egui::Context>>>,
    write: &mut (impl SinkExt<WsMessage, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    sequence: &mut Option<u64>,
    session_id: &mut Option<String>,
    heartbeat_interval_ms: &mut u64,
    hb_tx: &mpsc::UnboundedSender<()>,
    identified: &mut bool,
    identify: &Value,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let v: Value = serde_json::from_str(text)?;
    if let Some(s) = v["s"].as_u64() {
        *sequence = Some(s);
        state.write().sequence = Some(s);
    }
    match v["op"].as_i64().unwrap_or(-1) {
        10 => {
            *heartbeat_interval_ms = v["d"]["heartbeat_interval"].as_u64().unwrap_or(41_250);
            let interval = *heartbeat_interval_ms;
            let tx = hb_tx.clone();
            tokio::spawn(async move {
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
        0 => {
            let t = v["t"].as_str().unwrap_or("");
            let d = &v["d"];
            match t {
                "READY" => {
                    {
                        let mut s = state.write();
                        s.connected = true;
                        s.status = "Connected".into();
                        if let Some(sid) = d["session_id"].as_str() {
                            s.session_id = Some(sid.to_string());
                            *session_id = Some(sid.to_string());
                        }
                        let resume_url = d["resume_gateway_url"].as_str().map(|url| {
                            format!("{url}/?v=10&encoding=json&compress=zlib-stream")
                        });
                        if let Some(url) = resume_url.as_ref() {
                            s.resume_gateway_url = Some(url.clone());
                        }
                        if let Ok(user) = serde_json::from_value::<User>(d["user"].clone()) {
                            s.user = Some(user);
                        }
                        if let Ok(pcs) = serde_json::from_value::<Vec<PrivateChannel>>(
                            d["private_channels"].clone(),
                        ) {
                            s.private_channels = pcs;
                        }
                        if let Ok(rels) =
                            serde_json::from_value::<Vec<Value>>(d["relationships"].clone())
                        {
                            s.relationships = rels
                                .iter()
                                .filter_map(|r| {
                                    let id = r["user"]["id"].as_str()?.to_string();
                                    let kind = r["type"].as_u64()? as u8;
                                    Some((id, kind))
                                })
                                .collect();
                        }
                        if let Some(guilds) = d["guilds"].as_array() {
                            // Only keep unavailable guild stubs here; full data
                            // arrives via GUILD_CREATE (or the REST fallback).
                            s.guilds.clear();
                            for g in guilds {
                                let id = match g["id"].as_str() {
                                    Some(id) => id.to_string(),
                                    None => continue,
                                };
                                if g["unavailable"].as_bool().unwrap_or(false) {
                                    continue;
                                }
                                // READY guild entries are summaries without a
                                // `channels` array — build the stub manually so
                                // servers actually appear in the rail.
                                s.guilds.push(Guild {
                                    id,
                                    name: g["name"]
                                        .as_str()
                                        .unwrap_or("Server")
                                        .to_string(),
                                    icon: g["icon"].as_str().map(|s| s.to_string()),
                                    owner_id: g["owner_id"].as_str().map(|s| s.to_string()),
                                    channels: Vec::new(),
                                });
                            }
                        }
                    };
                    request_repaint(ctx_handle);

                    // Safety net: some token logins deliver READY with empty or
                    // missing payload sections. Backfill from REST so the UI is
                    // never left blank. Runs on a detached task, never blocks WS.
                    let tok = state.read().token.clone();
                    let st = Arc::clone(state);
                    let ctxr = Arc::clone(ctx_handle);
                    tokio::spawn(async move {
                        rest_backfill(&st, &ctxr, &tok).await;
                    });

                    // Tell the user which close code killed the session instead
                    // of swallowing it silently.
                    let st2 = Arc::clone(state);
                    let ctx2 = Arc::clone(ctx_handle);
                    tokio::spawn(async move {
                        while let Some(code) = poll_close_code(&st2) {
                            let msg = describe_close_code(code);
                            log::error!("Gateway closed with code {code}: {msg}");
                            {
                                let mut s = st2.write();
                                s.connected = false;
                                s.status = format!("Disconnected ({code}): {msg}");
                            }
                            request_repaint(&ctx2);
                        }
                    });
                }
                "GUILD_CREATE" => {
                    if let Ok(guild) = serde_json::from_value::<Guild>(d.clone()) {
                        let mut s = state.write();
                        if let Some(ex) = s.guilds.iter_mut().find(|g| g.id == guild.id) {
                            *ex = guild;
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
                            expires_at: chrono::Utc::now() + chrono::Duration::seconds(10),
                        });
                        drop(s);
                        request_repaint(ctx_handle);
                    }
                }
                _ => {}
            }
        }
        7 => return Err("server requested reconnect".into()),
        9 => {
            state.write().session_id = None;
            state.write().sequence = None;
            return Err("invalid session".into());
        }
        11 => {}
        _ => {}
    }
    Ok(())
}

fn request_repaint(ctx_handle: &Arc<Mutex<Option<egui::Context>>>) {
    if let Some(ctx) = ctx_handle.lock().as_ref() {
        ctx.request_repaint();
    }
}

/// Non-blocking peek at the last WebSocket close code Discord sent.
pub fn poll_close_code(state: &Arc<RwLock<AppState>>) -> Option<u16> {
    let rx_arc = state.read().close_rx.clone()?;
    let mut rx = rx_arc.lock();
    match rx.try_recv() {
        Ok(code) => Some(code),
        Err(_) => None,
    }
}

pub fn describe_close_code(code: u16) -> &'static str {
    match code {
        4000 => "bad payload",
        4001 => "opcode send before identifying",
        4002 => "decode error",
        4003 => "not authenticated",
        4004 => "authentication failed — token invalid/expired, or Identify was rejected (e.g. disallowed privileged intents)",
        4005 => "already authenticated",
        4007 => "invalid sequence number — resume failed",
        4008 => "rate limited (too many sends)",
        4009 => "session timed out — resume too late",
        4010 => "sharded too large",
        4011 => "shard required (official clients only)",
        4012 => "invalid API version",
        4013 => "disallowed intents — Identify rejected",
        4014 => "you are not allowed to use this event type",
        _ => "connection closed by Discord",
    }
}

/// REST fallback used after READY: guarantees the sidebar is populated even if
/// the Gateway delivered an empty/partial READY payload or GUILD_CREATE events
/// never arrived (common when Identify is rate-limited or intents are rejected).
async fn rest_backfill(
    state: &Arc<RwLock<AppState>>,
    ctx_handle: &Arc<Mutex<Option<egui::Context>>>,
    token: &str,
) {
    let client = RestClient::new(token);

    if state.read().user.is_none() {
        if let Ok(u) = client.get_current_user().await {
            state.write().user = Some(u);
            request_repaint(ctx_handle);
        }
    }

    if state.read().private_channels.is_empty() {
        match client.get_private_channels().await {
            Ok(pcs) => {
                if !pcs.is_empty() {
                    state.write().private_channels = pcs;
                    request_repaint(ctx_handle);
                }
            }
            Err(e) => log::warn!("REST DM backfill failed: {e}"),
        }
    }

    let guilds = match client.get_guilds().await {
        Ok(g) => g,
        Err(e) => {
            log::warn!("REST guild backfill failed: {e}");
            return;
        }
    };
    if guilds.is_empty() {
        return;
    }
    {
        let mut s = state.write();
        for g in &guilds {
            if !s.guilds.iter().any(|e| e.id == g.id) {
                s.guilds.push(g.clone());
            }
        }
    }
    request_repaint(ctx_handle);

    // Fetch channels for any guild still missing them (READY stubs have none).
    let missing: Vec<String> = state
        .read()
        .guilds
        .iter()
        .filter(|g| g.channels.is_empty())
        .map(|g| g.id.clone())
        .collect();
    for gid in missing {
        match client.get_guild_channels(&gid).await {
            Ok(chs) => {
                if let Some(g) = state.write().guilds.iter_mut().find(|g| g.id == gid) {
                    g.channels = chs;
                }
                request_repaint(ctx_handle);
            }
            Err(e) => log::warn!("channel fetch for guild {gid} failed: {e}"),
        }
    }
}

pub async fn load_channel_history(
    state: Arc<RwLock<AppState>>,
    channel_id: String,
    before: Option<String>,
) {
    let token = state.read().token.clone();
    let client = RestClient::new(&token);
    // Signature: get_messages(channel_id, limit, before)
    match client.get_messages(&channel_id, 50, before.as_deref()).await {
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

pub async fn send_message(state: Arc<RwLock<AppState>>, channel_id: String, content: String) {
    let token = state.read().token.clone();
    let client = RestClient::new(&token);
    let nonce = uuid::Uuid::new_v4().to_string();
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
            referenced_message: None,
        });
    }
    // Signature: send_message(channel_id, content, nonce: &str)
    match client.send_message(&channel_id, &content, &nonce).await {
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
