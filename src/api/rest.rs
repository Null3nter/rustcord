use crate::state::{Channel, Guild, Message, PrivateChannel, User};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use serde_json::json;
use thiserror::Error;

const API_BASE: &str = "https://discord.com/api/v10";

#[derive(Error, Debug)]
pub enum RestError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("API error {status}: {body}")]
    Api { status: u16, body: String },
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub struct RestClient {
    client: reqwest::Client,
    token: String,
}

impl RestClient {
    pub fn new(token: &str) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            ),
        );
        headers.insert("X-Discord-Locale", HeaderValue::from_static("en-US"));
        headers.insert("X-Discord-Timezone", HeaderValue::from_static("America/New_York"));

        // Realistic X-Super-Properties (base64 JSON client metadata)
        let super_props = json!({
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
        });
        let encoded = STANDARD.encode(super_props.to_string());
        headers.insert(
            "X-Super-Properties",
            HeaderValue::from_str(&encoded).unwrap(),
        );

        let client = reqwest::Client::builder()
            .default_headers(headers)
            .build()
            .expect("failed to build reqwest client");

        Self {
            client,
            token: token.to_string(),
        }
    }

    fn auth_headers(&self) -> HeaderMap {
        let mut h = HeaderMap::new();
        // User token — do NOT prepend "Bot "
        h.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&self.token).expect("invalid token header"),
        );
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        h
    }

    pub async fn get_messages(
        &self,
        channel_id: &str,
        limit: u32,
        before: Option<&str>,
    ) -> Result<Vec<Message>, RestError> {
        let mut url = format!(
            "{API_BASE}/channels/{channel_id}/messages?limit={limit}"
        );
        if let Some(b) = before {
            url.push_str(&format!("&before={b}"));
        }

        let resp = self
            .client
            .get(&url)
            .headers(self.auth_headers())
            .send()
            .await?;

        let status = resp.status().as_u16();
        let body = resp.text().await?;

        if !(200..300).contains(&status) {
            return Err(RestError::Api { status, body });
        }

        let mut msgs: Vec<Message> = serde_json::from_str(&body)?;
        // API returns newest first; we keep oldest→newest in state
        msgs.reverse();
        Ok(msgs)
    }

    pub async fn send_message(
        &self,
        channel_id: &str,
        content: &str,
        nonce: &str,
    ) -> Result<Message, RestError> {
        let url = format!("{API_BASE}/channels/{channel_id}/messages");
        let body = json!({
            "content": content,
            "nonce": nonce,
            "tts": false
        });

        let resp = self
            .client
            .post(&url)
            .headers(self.auth_headers())
            .json(&body)
            .send()
            .await?;

        let status = resp.status().as_u16();
        let text = resp.text().await?;

        if !(200..300).contains(&status) {
            return Err(RestError::Api { status, body: text });
        }

        Ok(serde_json::from_str(&text)?)
    }

    async fn get_json(&self, path: &str) -> Result<String, RestError> {
        let url = format!("{API_BASE}{path}");
        let resp = self
            .client
            .get(&url)
            .headers(self.auth_headers())
            .send()
            .await?;
        let status = resp.status().as_u16();
        let body = resp.text().await?;
        if !(200..300).contains(&status) {
            return Err(RestError::Api { status, body });
        }
        Ok(body)
    }

    /// GET /users/@me/guilds — summary guild objects (no channels).
    pub async fn get_guilds(&self) -> Result<Vec<Guild>, RestError> {
        let body = self.get_json("/users/@me/guilds").await?;
        Ok(serde_json::from_str(&body)?)
    }

    /// GET /users/@me/channels — DM and group DM channels.
    pub async fn get_private_channels(&self) -> Result<Vec<PrivateChannel>, RestError> {
        let body = self.get_json("/users/@me/channels").await?;
        Ok(serde_json::from_str(&body)?)
    }

    /// GET /guilds/{id}/channels — text/voice/category channels of a guild.
    pub async fn get_guild_channels(&self, guild_id: &str) -> Result<Vec<Channel>, RestError> {
        let body = self
            .get_json(&format!("/guilds/{guild_id}/channels"))
            .await?;
        Ok(serde_json::from_str(&body)?)
    }

    pub async fn get_current_user(&self) -> Result<User, RestError> {
        let url = format!("{API_BASE}/users/@me");
        let resp = self
            .client
            .get(&url)
            .headers(self.auth_headers())
            .send()
            .await?;

        let status = resp.status().as_u16();
        let body = resp.text().await?;
        if !(200..300).contains(&status) {
            return Err(RestError::Api { status, body });
        }
        Ok(serde_json::from_str(&body)?)
    }
}
