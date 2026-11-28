//! egui 3-column Discord-like UI.
//! Left rail (guilds/home) → channel/DM sidebar → main chat + bottom user bar.

use crate::api::gateway::{load_channel_history, send_message};
use crate::state::AppState;
use eframe::egui::{self, Color32, RichText, ScrollArea, Sense, Vec2};
use parking_lot::RwLock;
use std::sync::Arc;

pub struct DiscordApp {
    state: Arc<RwLock<AppState>>,
    /// Tracks the last channel we requested history for to avoid spam.
    last_history_request: Option<String>,
}

impl DiscordApp {
    pub fn new(state: Arc<RwLock<AppState>>, _cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            state,
            last_history_request: None,
        }
    }
}

impl eframe::App for DiscordApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Dark Discord-ish theme
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(30, 31, 34);
        visuals.window_fill = Color32::from_rgb(30, 31, 34);
        visuals.extreme_bg_color = Color32::from_rgb(43, 45, 49);
        visuals.faint_bg_color = Color32::from_rgb(35, 36, 40);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(43, 45, 49);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(53, 55, 60);
        visuals.widgets.active.bg_fill = Color32::from_rgb(63, 65, 70);
        visuals.selection.bg_fill = Color32::from_rgb(88, 101, 242);
        ctx.set_visuals(visuals);

        let state = Arc::clone(&self.state);

        // ── Leftmost rail (68 px) ──────────────────────────────────────────
        egui::SidePanel::left("rail")
            .exact_width(68.0)
            .resizable(false)
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                // Home / DMs button
                let home_selected = state.read().selected_guild_id.is_none();
                let home_btn = ui.add_sized(
                    [52.0, 52.0],
                    egui::Button::new(RichText::new("🏠").size(22.0))
                        .fill(if home_selected {
                            Color32::from_rgb(88, 101, 242)
                        } else {
                            Color32::from_rgb(43, 45, 49)
                        })
                        .rounding(16.0),
                );
                if home_btn.clicked() {
                    let mut s = state.write();
                    s.selected_guild_id = None;
                    s.selected_channel_id = None;
                }
                home_btn.on_hover_text("Direct Messages");

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                ScrollArea::vertical().show(ui, |ui| {
                    let guilds: Vec<_> = {
                        let s = state.read();
                        s.guilds
                            .iter()
                            .map(|g| (g.id.clone(), g.name.clone(), g.icon.clone()))
                            .collect()
                    };
                    for (id, name, _icon) in guilds {
                        let selected = state.read().selected_guild_id.as_deref() == Some(&id);
                        // Simple letter avatar
                        let letter = name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "?".into());
                        let btn = ui.add_sized(
                            [52.0, 52.0],
                            egui::Button::new(RichText::new(letter).size(18.0).strong())
                                .fill(if selected {
                                    Color32::from_rgb(88, 101, 242)
                                } else {
                                    Color32::from_rgb(43, 45, 49)
                                })
                                .rounding(16.0),
                        );
                        if btn.clicked() {
                            let mut s = state.write();
                            s.selected_guild_id = Some(id);
                            s.selected_channel_id = None;
                        }
                        btn.on_hover_text(&name);
                        ui.add_space(4.0);
                    }
                });
            });

        // ── Channel / DM sidebar (240 px) ──────────────────────────────────
        egui::SidePanel::left("sidebar")
            .exact_width(240.0)
            .resizable(false)
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                let selected_guild = state.read().selected_guild_id.clone();

                if selected_guild.is_none() {
                    // ── DM list ──────────────────────────────────────
                    ui.heading(RichText::new("Direct Messages").size(16.0));
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);

                    ScrollArea::vertical().show(ui, |ui| {
                        let channels: Vec<_> = {
                            let s = state.read();
                            s.private_channels
                                .iter()
                                .map(|pc| {
                                    let name = if pc.r#type == 3 {
                                        pc.name.clone().unwrap_or_else(|| {
                                            pc.recipients
                                                .iter()
                                                .map(AppState::display_name)
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        })
                                    } else {
                                        pc.recipients
                                            .first()
                                            .map(AppState::display_name)
                                            .unwrap_or_else(|| "Unknown".into())
                                    };
                                    (pc.id.clone(), name, pc.last_message_id.clone())
                                })
                                .collect()
                        };

                        for (id, name, _) in channels {
                            let selected =
                                state.read().selected_channel_id.as_deref() == Some(&id);
                            let response = ui.selectable_label(
                                selected,
                                RichText::new(format!("  {name}")).size(13.5),
                            );
                            if response.clicked() {
                                {
                                    let mut s = state.write();
                                    s.selected_channel_id = Some(id.clone());
                                }
                                // Request history if needed
                                let needs_load = {
                                    let s = state.read();
                                    !s.messages.contains_key(&id)
                                        || s.messages.get(&id).map(|m| m.is_empty()).unwrap_or(true)
                                };
                                if needs_load && self.last_history_request.as_deref() != Some(&id)
                                {
                                    self.last_history_request = Some(id.clone());
                                    let st = Arc::clone(&state);
                                    tokio::spawn(async move {
                                        load_channel_history(st, id, None).await;
                                    });
                                }
                            }
                        }
                    });
                } else {
                    // ── Guild channels ───────────────────────────────────
                    let guild_name = {
                        let s = state.read();
                        s.guilds
                            .iter()
                            .find(|g| Some(&g.id) == selected_guild.as_ref())
                            .map(|g| g.name.clone())
                            .unwrap_or_else(|| "Server".into())
                    };
                    ui.heading(RichText::new(&guild_name).size(15.0).strong());
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);

                    ScrollArea::vertical().show(ui, |ui| {
                        let channels: Vec<_> = {
                            let s = state.read();
                            s.guilds
                                .iter()
                                .find(|g| Some(&g.id) == selected_guild.as_ref())
                                .map(|g| {
                                    let mut chs = g.channels.clone();
                                    chs.sort_by_key(|c| c.position.unwrap_or(0));
                                    chs
                                })
                                .unwrap_or_default()
                        };

                        for ch in channels {
                            // Skip categories for now or show as headers
                            if ch.r#type == 4 {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        ch.name
                                            .as_deref()
                                            .unwrap_or("CATEGORY")
                                            .to_uppercase(),
                                    )
                                    .size(11.0)
                                    .color(Color32::from_rgb(148, 155, 164)),
                                );
                                continue;
                            }
                            let prefix = match ch.r#type {
                                0 | 5 => "#",
                                2 => "🔊",
                                13 => "🎙",
                                _ => "•",
                            };
                            let name = ch.name.unwrap_or_else(|| "unknown".into());
                            let selected =
                                state.read().selected_channel_id.as_deref() == Some(&ch.id);
                            let response = ui.selectable_label(
                                selected,
                                RichText::new(format!("  {prefix} {name}")).size(13.5),
                            );
                            if response.clicked() && (ch.r#type == 0 || ch.r#type == 5) {
                                let id = ch.id.clone();
                                {
                                    let mut s = state.write();
                                    s.selected_channel_id = Some(id.clone());
                                }
                                let needs_load = {
                                    let s = state.read();
                                    !s.messages.contains_key(&id)
                                        || s.messages.get(&id).map(|m| m.is_empty()).unwrap_or(true)
                                };
                                if needs_load && self.last_history_request.as_deref() != Some(&id)
                                {
                                    self.last_history_request = Some(id.clone());
                                    let st = Arc::clone(&state);
                                    tokio::spawn(async move {
                                        load_channel_history(st, id, None).await;
                                    });
                                }
                            }
                        }
                    });
                }
            });

        // ── Bottom user bar ────────────────────────────────────────────
        egui::TopBottomPanel::bottom("user_bar")
            .exact_height(52.0)
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(12.0);
                    let (name, status, connected) = {
                        let s = state.read();
                        let name = s
                            .user
                            .as_ref()
                            .map(AppState::display_name)
                            .unwrap_or_else(|| "…".into());
                        (name, s.status.clone(), s.connected)
                    };
                    ui.label(RichText::new(&name).size(13.0).strong());
                    ui.add_space(8.0);
                    let status_color = if connected {
                        Color32::from_rgb(35, 165, 90)
                    } else {
                        Color32::from_rgb(237, 66, 69)
                    };
                    ui.label(
                        RichText::new(if connected { "● Online" } else { "○ Offline" })
                            .size(11.0)
                            .color(status_color),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(&status)
                                .size(11.0)
                                .color(Color32::from_rgb(148, 155, 164)),
                        );
                    });
                });
            });

        // ── Main central panel (messages + input) ──────────────────────────
        egui::CentralPanel::default().show(ctx, |ui| {
            let selected_channel = state.read().selected_channel_id.clone();

            if let Some(channel_id) = selected_channel {
                // Header
                let channel_name = state.read().channel_name(&channel_id);
                ui.horizontal(|ui| {
                    ui.heading(RichText::new(format!("# {channel_name}")).size(16.0));
                });
                ui.separator();

                // Message list
                let messages: Vec<_> = {
                    let s = state.read();
                    s.messages
                        .get(&channel_id)
                        .cloned()
                        .unwrap_or_default()
                };

                // Typing indicators
                let typing_text = {
                    let s = state.read();
                    let now = chrono::Utc::now();
                    let names: Vec<_> = s
                        .typing
                        .iter()
                        .filter(|t| t.channel_id == channel_id && t.expires_at > now)
                        .filter_map(|t| {
                            // Try to resolve name from private channels or just show id
                            s.private_channels
                                .iter()
                                .flat_map(|pc| pc.recipients.iter())
                                .find(|u| u.id == t.user_id)
                                .map(AppState::display_name)
                        })
                        .collect();
                    if names.is_empty() {
                        String::new()
                    } else if names.len() == 1 {
                        format!("{} is typing…", names[0])
                    } else {
                        format!("{} are typing…", names.join(", "))
                    }
                };

                let available_height = ui.available_height() - 80.0; // leave room for input
                ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .max_height(available_height)
                    .show(ui, |ui| {
                        ui.add_space(8.0);
                        for msg in &messages {
                            ui.horizontal_wrapped(|ui| {
                                let author = AppState::display_name(&msg.author);
                                let time = msg.timestamp.format("%H:%M").to_string();
                                let color = if msg.pending {
                                    Color32::from_rgb(148, 155, 164)
                                } else {
                                    Color32::from_rgb(88, 101, 242)
                                };
                                ui.label(
                                    RichText::new(format!("{author}"))
                                        .size(13.5)
                                        .strong()
                                        .color(color),
                                );
                                ui.label(
                                    RichText::new(format!("  {time}"))
                                        .size(11.0)
                                        .color(Color32::from_rgb(148, 155, 164)),
                                );
                            });
                            ui.label(RichText::new(&msg.content).size(13.5));
                            if !msg.attachments.is_empty() {
                                for att in &msg.attachments {
                                    ui.hyperlink_to(
                                        format!("📎 {}", att.filename),
                                        &att.url,
                                    );
                                }
                            }
                            ui.add_space(6.0);
                        }
                    });

                if !typing_text.is_empty() {
                    ui.label(
                        RichText::new(typing_text)
                            .size(12.0)
                            .italics()
                            .color(Color32::from_rgb(148, 155, 164)),
                    );
                }

                ui.add_space(4.0);
                ui.separator();

                // Message input
                ui.horizontal(|ui| {
                    let mut draft = state.read().message_draft.clone();
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut draft)
                            .desired_width(ui.available_width() - 80.0)
                            .desired_rows(1)
                            .hint_text("Message…")
                            .frame(true),
                    );
                    // Update draft
                    {
                        let mut s = state.write();
                        s.message_draft = draft.clone();
                    }

                    let send_clicked = ui
                        .add_sized(
                            [60.0, 28.0],
                            egui::Button::new(RichText::new("Send").strong()),
                        )
                        .clicked();

                    let enter_pressed = response.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);

                    if (send_clicked || enter_pressed) && !draft.trim().is_empty() {
                        let content = draft.trim().to_string();
                        {
                            let mut s = state.write();
                            s.message_draft.clear();
                        }
                        let st = Arc::clone(&state);
                        let ch = channel_id.clone();
                        tokio::spawn(async move {
                            send_message(st, ch, content).await;
                        });
                        // Keep focus
                        response.request_focus();
                    }
                });
            } else {
                // Empty state
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.heading(
                        RichText::new("Select a channel or DM")
                            .size(20.0)
                            .color(Color32::from_rgb(148, 155, 164)),
                    );
                    ui.label(
                        RichText::new("or wait for the Gateway to finish connecting…")
                            .size(14.0)
                            .color(Color32::from_rgb(100, 105, 115)),
                    );
                });
            }
        });

        // Continuous low-rate repaint so typing indicators & connection status stay fresh
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}
