//! Discord Remote Auth v2 — QR code login via the official mobile app.
//!
//! 1. Connect wss://remote-auth-gateway.discord.gg/?v=2
//! 2. hello → RSA-2048 → init (SPKI public key)
//! 3. nonce_proof → decrypt OAEP-SHA256 → SHA-256 base64url proof
//! 4. pending_remote_init → QR https://discord.com/ra/{fingerprint}
//! 5. pending_ticket → decrypt user payload
//! 6. pending_login → ticket exchange → decrypt user token

use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
use futures_util::{SinkExt, StreamExt};
use rand::rngs::OsRng;
use rsa::pkcs8::EncodePublicKey;
use rsa::{Oaep, RsaPrivateKey, RsaPublicKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio_tungstenite::{connect_async, tungstenite::{client::IntoClientRequest, Message}};

const RA_WS: &str = "wss://remote-auth-gateway.discord.gg/?v=2";
const RA_LOGIN: &str = "https://discord.com/api/v9/users/@me/remote-auth/login";

#[derive(Debug, Error)]
pub enum RemoteAuthError {
    #[error("WebSocket: {0}")]
    Ws(String),
    #[error("Crypto: {0}")]
    Crypto(String),
    #[error("HTTP: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Remote auth cancelled")]
    Cancelled,
    #[error("Timed out waiting for QR scan")]
    Timeout,
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone)]
pub enum RemoteAuthEvent {
    QrReady { url: String, fingerprint: String },
    UserScanned { user_id: String, username: String, discriminator: String, avatar: Option<String> },
    Token(String),
    Status(String),
    Error(String),
}

fn decrypt_oaep(priv_key: &RsaPrivateKey, b64: &str) -> Result<Vec<u8>, RemoteAuthError> {
    let bytes = STANDARD.decode(b64).map_err(|e| RemoteAuthError::Crypto(e.to_string()))?;
    let padding = Oaep::new::<Sha256>();
    priv_key.decrypt(padding, &bytes).map_err(|e| RemoteAuthError::Crypto(e.to_string()))
}

fn spki_public_key_b64(pub_key: &RsaPublicKey) -> Result<String, RemoteAuthError> {
    let der = pub_key.to_public_key_der().map_err(|e| RemoteAuthError::Crypto(e.to_string()))?;
    Ok(STANDARD.encode(der.as_bytes()))
}

fn proof_from_nonce(priv_key: &RsaPrivateKey, encrypted_nonce_b64: &str) -> Result<String, RemoteAuthError> {
    let nonce = decrypt_oaep(priv_key, encrypted_nonce_b64)?;
    let hash = Sha256::digest(&nonce);
    Ok(URL_SAFE_NO_PAD.encode(hash))
}

pub async fn run_remote_auth<F>(mut on_event: F) -> Result<String, RemoteAuthError>
where
    F: FnMut(RemoteAuthEvent) + Send,
{
    on_event(RemoteAuthEvent::Status("Generating secure keypair…".into()));
    let mut rng = OsRng;
    let priv_key = RsaPrivateKey::new(&mut rng, 2048).map_err(|e| RemoteAuthError::Crypto(e.to_string()))?;
    let pub_key = RsaPublicKey::from(&priv_key);
    let encoded_public_key = spki_public_key_b64(&pub_key)?;

    on_event(RemoteAuthEvent::Status("Connecting to Discord…".into()));
    let mut request = RA_WS.into_client_request().map_err(|e| RemoteAuthError::Ws(e.to_string()))?;
    request.headers_mut().insert(http::header::ORIGIN, http::HeaderValue::from_static("https://discord.com"));

    let (ws, _) = connect_async(request).await.map_err(|e| RemoteAuthError::Ws(e.to_string()))?;
    let (mut write, mut read) = ws.split();
    let mut token_result: Option<String> = None;

    while let Some(msg) = read.next().await {
        let msg = msg.map_err(|e| RemoteAuthError::Ws(e.to_string()))?;
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        let v: Value = serde_json::from_str(&text)?;
        let op = v["op"].as_str().unwrap_or("");

        match op {
            "hello" => {
                on_event(RemoteAuthEvent::Status("Handshaking…".into()));
                let init = json!({"op": "init", "encoded_public_key": encoded_public_key});
                write.send(Message::Text(init.to_string().into())).await.map_err(|e| RemoteAuthError::Ws(e.to_string()))?;
            }
            "nonce_proof" => {
                let enc = v["encrypted_nonce"].as_str().unwrap_or("");
                let proof = proof_from_nonce(&priv_key, enc)?;
                let pkt = json!({"op": "nonce_proof", "proof": proof});
                write.send(Message::Text(pkt.to_string().into())).await.map_err(|e| RemoteAuthError::Ws(e.to_string()))?;
            }
            "pending_remote_init" => {
                let fingerprint = v["fingerprint"].as_str().unwrap_or("").to_string();
                let url = format!("https://discord.com/ra/{fingerprint}");
                on_event(RemoteAuthEvent::QrReady { url: url.clone(), fingerprint });
                on_event(RemoteAuthEvent::Status("Scan this QR code with the Discord mobile app".into()));
            }
            "pending_ticket" | "pending_finish" => {
                if let Some(enc) = v["encrypted_user_payload"].as_str() {
                    if let Ok(plain) = decrypt_oaep(&priv_key, enc) {
                        if let Ok(s) = String::from_utf8(plain) {
                            let parts: Vec<&str> = s.splitn(4, ':').collect();
                            if parts.len() >= 4 {
                                on_event(RemoteAuthEvent::UserScanned {
                                    user_id: parts[0].into(),
                                    discriminator: parts[1].into(),
                                    avatar: if parts[2].is_empty() { None } else { Some(parts[2].into()) },
                                    username: parts[3].into(),
                                });
                                on_event(RemoteAuthEvent::Status("Confirm login on your phone…".into()));
                            }
                        }
                    }
                }
            }
            "pending_login" => {
                let ticket = v["ticket"].as_str().unwrap_or("").to_string();
                on_event(RemoteAuthEvent::Status("Exchanging ticket…".into()));
                let client = reqwest::Client::new();
                let resp = client.post(RA_LOGIN).header("Content-Type", "application/json")
                    .json(&json!({"ticket": ticket})).send().await?;
                let status = resp.status();
                let body = resp.text().await?;
                if !status.is_success() {
                    return Err(RemoteAuthError::Other(format!("ticket exchange failed: {status} {body}")));
                }
                let data: Value = serde_json::from_str(&body)?;
                let enc_token = data["encrypted_token"].as_str()
                    .ok_or_else(|| RemoteAuthError::Other("no encrypted_token".into()))?;
                let token_bytes = decrypt_oaep(&priv_key, enc_token)?;
                let token = String::from_utf8(token_bytes).map_err(|e| RemoteAuthError::Crypto(e.to_string()))?;
                on_event(RemoteAuthEvent::Token(token.clone()));
                token_result = Some(token);
                break;
            }
            "finish" => {
                if let Some(enc) = v["encrypted_token"].as_str() {
                    let token_bytes = decrypt_oaep(&priv_key, enc)?;
                    let token = String::from_utf8(token_bytes).map_err(|e| RemoteAuthError::Crypto(e.to_string()))?;
                    on_event(RemoteAuthEvent::Token(token.clone()));
                    token_result = Some(token);
                    break;
                }
            }
            "cancel" => return Err(RemoteAuthError::Cancelled),
            "heartbeat_ack" => {}
            _ => log::debug!("remote-auth unhandled op={op}"),
        }

        let hb = json!({"op": "heartbeat"});
        let _ = write.send(Message::Text(hb.to_string().into())).await;
    }

    token_result.ok_or(RemoteAuthError::Timeout)
}

pub fn qr_to_rgba(url: &str, scale: u32) -> Result<(Vec<u8>, u32, u32), String> {
    use qrcode::QrCode;
    let code = QrCode::new(url.as_bytes()).map_err(|e| e.to_string())?;
    let scale = scale.max(4);
    let modules = code.to_colors();
    let width = code.width();
    let quiet = 2usize;
    let side = (width + quiet * 2) as u32 * scale;
    let mut rgba = vec![255u8; (side * side * 4) as usize];
    for y in 0..width {
        for x in 0..width {
            if !matches!(modules[y * width + x], qrcode::Color::Dark) { continue; }
            let px = ((x + quiet) as u32) * scale;
            let py = ((y + quiet) as u32) * scale;
            for dy in 0..scale {
                for dx in 0..scale {
                    let i = (((py + dy) * side + (px + dx)) * 4) as usize;
                    rgba[i] = 0; rgba[i+1] = 0; rgba[i+2] = 0; rgba[i+3] = 255;
                }
            }
        }
    }
    Ok((rgba, side, side))
}
