use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    pub discriminator: Option<String>,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
    pub bot: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivateChannel {
    pub id: String,
    pub r#type: u8, // 1 = DM, 3 = Group DM
    pub recipients: Vec<User>,
    pub last_message_id: Option<String>,
    pub name: Option<String>, // Group DM name
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Guild {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub owner_id: Option<String>,
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub r#type: u8, // 0 text, 2 voice, 4 category, etc.
    pub name: Option<String>,
    pub parent_id: Option<String>,
    pub position: Option<i64>,
    pub topic: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    pub author: User,
    pub content: String,
    pub timestamp: DateTime<Utc>,
    pub edited_timestamp: Option<DateTime<Utc>>,
    pub nonce: Option<String>,
    pub referenced_message: Option<Box<Message>>,
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub pending: bool, // optimistic UI flag
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub url: String,
    pub size: u64,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TypingIndicator {
    pub user_id: String,
    pub channel_id: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Default)]
pub struct AppState {
    pub token: String,
    pub user: Option<User>,
    pub session_id: Option<String>,
    pub resume_gateway_url: Option<String>,
    pub sequence: Option<u64>,

    // Navigation
    pub selected_guild_id: Option<String>, // None = Home / DMs
    pub selected_channel_id: Option<String>,

    // Data
    pub private_channels: Vec<PrivateChannel>,
    pub guilds: Vec<Guild>,
    pub messages: HashMap<String, Vec<Message>>, // channel_id -> messages (newest last)
    pub typing: Vec<TypingIndicator>,

    // UI helpers
    pub message_draft: String,
    pub status: String,
    pub connected: bool,

    // Voice (Phase 3)
    pub voice_channel_id: Option<String>,
    pub self_mute: bool,
    pub self_deaf: bool,
}

impl AppState {
    pub fn new(token: String) -> Self {
        Self {
            token,
            status: "Connecting…".into(),
            ..Default::default()
        }
    }

    pub fn display_name(user: &User) -> String {
        user.global_name
            .clone()
            .unwrap_or_else(|| user.username.clone())
    }

    pub fn channel_name(&self, channel_id: &str) -> String {
        if let Some(pc) = self.private_channels.iter().find(|c| c.id == channel_id) {
            if pc.r#type == 3 {
                return pc
                    .name
                    .clone()
                    .unwrap_or_else(|| {
                        pc.recipients
                            .iter()
                            .map(Self::display_name)
                            .collect::<Vec<_>>()
                            .join(", ")
                    });
            }
            if let Some(r) = pc.recipients.first() {
                return Self::display_name(r);
            }
            return "Unknown DM".into();
        }
        for g in &self.guilds {
            if let Some(c) = g.channels.iter().find(|c| c.id == channel_id) {
                return c.name.clone().unwrap_or_else(|| "#unknown".into());
            }
        }
        "Unknown".into()
    }
}
