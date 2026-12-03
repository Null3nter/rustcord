use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

fn deserialize_nonce<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let v = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match v {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(other) => Some(other.to_string()),
    })
}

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
    pub r#type: u8,
    pub recipients: Vec<User>,
    pub last_message_id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Guild {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub owner_id: Option<String>,
    #[serde(default)]
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GuildMember {
    pub user: Option<User>,
    pub nick: Option<String>,
    pub roles: Vec<String>,
    #[serde(default)]
    pub joined_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub r#type: u8,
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
    #[serde(default)]
    pub content: String,
    pub timestamp: DateTime<Utc>,
    pub edited_timestamp: Option<DateTime<Utc>>,
    #[serde(default, deserialize_with = "deserialize_nonce")]
    pub nonce: Option<String>,
    #[serde(default)]
    pub referenced_message: Option<Box<Message>>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub pending: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub url: String,
    #[serde(default)]
    pub size: u64,
    pub content_type: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct TypingIndicator {
    pub user_id: String,
    pub channel_id: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct OpenImage {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub rgba: Option<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StickyNote {
    pub id: String,
    pub title: String,
    pub body: String,
    pub color_idx: usize,
    pub pos: Option<[f32; 2]>,
    pub open: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ChatPane {
    pub channel_id: Option<String>,
    pub draft: String,
    pub scroll_to_bottom: bool,
}

#[derive(Debug, Default)]
pub struct AppState {
    pub token: String,
    pub user: Option<User>,
    pub session_id: Option<String>,
    pub resume_gateway_url: Option<String>,
    pub sequence: Option<u64>,

    /// Set by the UI when the user logs out; the gateway task observes this
    /// and stops its reconnect loop so the runtime can be shut down.
    pub logout_requested: bool,

    /// Inline confirmation state for the Log out button in the user bar.
    pub show_logout_confirm: bool,

    /// WebSocket close codes reported by Discord (e.g. 4004 disallowed intent).
    /// Created lazily by the gateway task; `Arc` so it survives Default.
    pub close_codes:
        Option<std::sync::Arc<tokio::sync::mpsc::UnboundedSender<u16>>>,
    pub close_rx:
        Option<std::sync::Arc<parking_lot::Mutex<tokio::sync::mpsc::UnboundedReceiver<u16>>>>,

    pub selected_guild_id: Option<String>,
    pub selected_channel_id: Option<String>,

    pub private_channels: Vec<PrivateChannel>,
    pub guilds: Vec<Guild>,
    pub messages: HashMap<String, Vec<Message>>,
    pub typing: Vec<TypingIndicator>,

    pub message_draft: String,
    pub status: String,
    pub connected: bool,

    pub voice_channel_id: Option<String>,
    pub self_mute: bool,
    pub self_deaf: bool,

    pub chat_panes: Vec<ChatPane>,
    pub focused_pane: usize,

    pub open_images: Vec<OpenImage>,
    pub show_image_area: bool,

    pub sticky_notes: Vec<StickyNote>,
    pub show_sticky_panel: bool,

    pub show_member_list: bool,
    pub pinned_member_ids: HashSet<String>,
    pub friend_ids: HashSet<String>,
    pub friends_on_top: bool,
    pub local_nicknames: HashMap<String, String>,
    pub user_notes: HashMap<String, String>,
    pub relationships: Vec<(String, u8)>,
}

impl AppState {
    pub fn new(token: String) -> Self {
        Self {
            token,
            status: "Connecting…".into(),
            chat_panes: vec![ChatPane {
                channel_id: None,
                draft: String::new(),
                scroll_to_bottom: true,
            }],
            focused_pane: 0,
            show_member_list: true,
            friends_on_top: true,
            show_image_area: true,
            ..Default::default()
        }
    }

    pub fn display_name(user: &User) -> String {
        user.global_name
            .clone()
            .unwrap_or_else(|| user.username.clone())
    }

    pub fn display_name_local(&self, user: &User) -> String {
        if let Some(nick) = self.local_nicknames.get(&user.id) {
            return nick.clone();
        }
        Self::display_name(user)
    }

    pub fn channel_name(&self, channel_id: &str) -> String {
        if let Some(pc) = self.private_channels.iter().find(|c| c.id == channel_id) {
            if pc.r#type == 3 {
                return pc.name.clone().unwrap_or_else(|| {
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

    pub fn is_image_attachment(att: &Attachment) -> bool {
        if let Some(ct) = &att.content_type {
            return ct.starts_with("image/");
        }
        let lower = att.filename.to_lowercase();
        lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".gif")
            || lower.ends_with(".webp")
            || lower.ends_with(".bmp")
    }

    pub fn ensure_pane_count(&mut self, n: usize) {
        let n = n.clamp(1, 4);
        while self.chat_panes.len() < n {
            self.chat_panes.push(ChatPane {
                channel_id: None,
                draft: String::new(),
                scroll_to_bottom: true,
            });
        }
        while self.chat_panes.len() > n {
            self.chat_panes.pop();
        }
        if self.focused_pane >= self.chat_panes.len() {
            self.focused_pane = 0;
        }
    }

    pub fn add_sticky(&mut self) {
        let id = uuid::Uuid::new_v4().to_string();
        let idx = self.sticky_notes.len() % 6;
        self.sticky_notes.push(StickyNote {
            id,
            title: "Note".into(),
            body: String::new(),
            color_idx: idx,
            pos: None,
            open: true,
        });
    }

    pub fn open_image_viewer(&mut self, att: &Attachment) {
        if self.open_images.iter().any(|i| i.url == att.url) {
            return;
        }
        self.open_images.push(OpenImage {
            id: att.id.clone(),
            url: att.url.clone(),
            filename: att.filename.clone(),
            rgba: None,
            width: att.width.unwrap_or(0),
            height: att.height.unwrap_or(0),
            loading: true,
            error: None,
        });
        self.show_image_area = true;
    }
}
