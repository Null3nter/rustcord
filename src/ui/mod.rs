pub mod login;
pub mod warning;

// Discord UI: split-focus, images, members, sticky notes.
use crate::api::gateway::{load_channel_history, send_message};
use crate::state::AppState;
use eframe::egui::{self, Color32, RichText, ScrollArea, TextureHandle, Vec2};
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub struct DiscordApp {
    state: Arc<RwLock<AppState>>,
    rt: tokio::runtime::Handle,
    last_history_request: Option<String>,
    image_textures: HashMap<String, TextureHandle>,
    pending_fetches: HashSet<String>,
    /// Set by the user-bar Log out button; consumed by RootApp.
    pub logout_requested: bool,
}

impl DiscordApp {
    pub fn new(state: Arc<RwLock<AppState>>, _cc: &eframe::CreationContext<'_>) -> Self {
        // Kept for API compatibility; without a runtime handle there is
        // nothing to spawn onto, so fall back to blocking REST loads.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let handle = rt.handle().clone();
        std::mem::forget(rt);
        Self {
            state,
            rt: handle,
            last_history_request: None,
            image_textures: HashMap::new(),
            pending_fetches: HashSet::new(),
            logout_requested: false,
        }
    }

    pub fn new_after_login(state: Arc<RwLock<AppState>>, rt: tokio::runtime::Handle) -> Self {
        Self {
            state,
            rt,
            last_history_request: None,
            image_textures: HashMap::new(),
            pending_fetches: HashSet::new(),
            logout_requested: false,
        }
    }

    fn request_history(&mut self, channel_id: &str) {
        let needs = {
            let s = self.state.read();
            !s.messages.contains_key(channel_id)
                || s.messages.get(channel_id).map(|m| m.is_empty()).unwrap_or(true)
        };
        if needs && self.last_history_request.as_deref() != Some(channel_id) {
            self.last_history_request = Some(channel_id.to_string());
            let st = Arc::clone(&self.state);
            let id = channel_id.to_string();
            self.rt.spawn(async move {
                load_channel_history(st, id, None).await;
            });
        }
    }
}

impl eframe::App for DiscordApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(30, 31, 34);
        visuals.window_fill = Color32::from_rgb(30, 31, 34);
        visuals.extreme_bg_color = Color32::from_rgb(43, 45, 49);
        visuals.selection.bg_fill = Color32::from_rgb(88, 101, 242);
        ctx.set_visuals(visuals);
        let state = Arc::clone(&self.state);

        egui::TopBottomPanel::top("toolbar")
            .exact_height(36.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Rustcord").strong());
                    ui.separator();
                    ui.label("Split:");
                    for n in 1..=4 {
                        let cur = state.read().chat_panes.len();
                        if ui.selectable_label(cur == n, format!("{n}")).clicked() {
                            state.write().ensure_pane_count(n);
                        }
                    }
                    ui.separator();
                    if ui.button("Sticky").clicked() {
                        state.write().add_sticky();
                    }
                    let m = state.read().show_member_list;
                    if ui.selectable_label(m, "Members").clicked() {
                        state.write().show_member_list = !m;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (status, connected) = {
                            let s = state.read();
                            (s.status.clone(), s.connected)
                        };
                        let c = if connected {
                            Color32::from_rgb(35, 165, 90)
                        } else {
                            Color32::from_rgb(237, 66, 69)
                        };
                        ui.label(RichText::new(status).size(11.0).color(Color32::GRAY));
                        ui.label(
                            RichText::new(if connected { "Online" } else { "Offline" })
                                .size(11.0)
                                .color(c),
                        );
                    });
                });
            });

        egui::SidePanel::left("rail")
            .exact_width(68.0)
            .resizable(false)
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                let home = state.read().selected_guild_id.is_none();
                let btn = ui.add_sized(
                    [52.0, 52.0],
                    egui::Button::new(RichText::new("H").size(22.0))
                        .fill(if home {
                            Color32::from_rgb(88, 101, 242)
                        } else {
                            Color32::from_rgb(43, 45, 49)
                        })
                        .rounding(16.0),
                );
                if btn.clicked() {
                    let mut s = state.write();
                    s.selected_guild_id = None;
                    s.selected_channel_id = None;
                }
                ui.separator();
                ScrollArea::vertical().show(ui, |ui| {
                    let guilds: Vec<_> = state
                        .read()
                        .guilds
                        .iter()
                        .map(|g| (g.id.clone(), g.name.clone()))
                        .collect();
                    for (id, name) in guilds {
                        let sel = state.read().selected_guild_id.as_deref() == Some(&id);
                        let letter = name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "?".into());
                        let b = ui.add_sized(
                            [52.0, 52.0],
                            egui::Button::new(RichText::new(letter).size(18.0).strong())
                                .fill(if sel {
                                    Color32::from_rgb(88, 101, 242)
                                } else {
                                    Color32::from_rgb(43, 45, 49)
                                })
                                .rounding(16.0),
                        );
                        if b.clicked() {
                            let mut s = state.write();
                            s.selected_guild_id = Some(id);
                            s.selected_channel_id = None;
                        }
                        b.on_hover_text(&name);
                        ui.add_space(4.0);
                    }
                });
            });

        egui::SidePanel::left("sidebar")
            .exact_width(240.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                let sg = state.read().selected_guild_id.clone();
                if sg.is_none() {
                    ui.heading(RichText::new("Direct Messages").size(16.0));
                    ui.separator();
                    ScrollArea::vertical().show(ui, |ui| {
                        let chans: Vec<_> = {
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
                                    (pc.id.clone(), name)
                                })
                                .collect()
                        };
                        for (id, name) in chans {
                            let sel = state.read().selected_channel_id.as_deref() == Some(&id);
                            if ui.selectable_label(sel, format!("  {name}")).clicked() {
                                self.select_channel(&state, id);
                            }
                        }
                    });
                } else {
                    let gname = state
                        .read()
                        .guilds
                        .iter()
                        .find(|g| Some(&g.id) == sg.as_ref())
                        .map(|g| g.name.clone())
                        .unwrap_or_else(|| "Server".into());
                    ui.heading(RichText::new(&gname).size(15.0).strong());
                    ui.separator();
                    ScrollArea::vertical().show(ui, |ui| {
                        let channels = {
                            let s = state.read();
                            s.guilds
                                .iter()
                                .find(|g| Some(&g.id) == sg.as_ref())
                                .map(|g| {
                                    let mut chs = g.channels.clone();
                                    chs.sort_by_key(|c| c.position.unwrap_or(0));
                                    chs
                                })
                                .unwrap_or_default()
                        };
                        for ch in channels {
                            if ch.r#type == 4 {
                                ui.label(
                                    RichText::new(
                                        ch.name.as_deref().unwrap_or("CATEGORY").to_uppercase(),
                                    )
                                    .size(11.0)
                                    .color(Color32::GRAY),
                                );
                                continue;
                            }
                            let prefix = match ch.r#type {
                                0 | 5 => "#",
                                2 => "~",
                                _ => "·",
                            };
                            let name = ch.name.unwrap_or_else(|| "unknown".into());
                            let sel = state.read().selected_channel_id.as_deref() == Some(&ch.id);
                            if ui
                                .selectable_label(sel, format!("  {prefix} {name}"))
                                .clicked()
                                && (ch.r#type == 0 || ch.r#type == 5)
                            {
                                self.select_channel(&state, ch.id);
                            }
                        }
                    });
                }
            });

        egui::TopBottomPanel::bottom("user_bar")
            .exact_height(48.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(12.0);
                    let name = state
                        .read()
                        .user
                        .as_ref()
                        .map(AppState::display_name)
                        .unwrap_or_else(|| "…".into());
                    ui.label(RichText::new(name).strong());

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let logout_open = state.read().show_logout_confirm;
                        if !logout_open {
                            if ui
                                .button(
                                    RichText::new("Log out")
                                        .size(12.0)
                                        .color(Color32::from_rgb(237, 66, 69)),
                                )
                                .clicked()
                            {
                                state.write().show_logout_confirm = true;
                            }
                        } else {
                            ui.label(RichText::new("Log out of this account?").size(12.0));
                            if ui.button("Yes, log out").clicked() {
                                self.logout_requested = true;
                            }
                            if ui.small_button("Cancel").clicked() {
                                state.write().show_logout_confirm = false;
                            }
                        }
                    });
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let pane_count = state.read().chat_panes.len().max(1);
            let chat_h = ui.available_height().max(120.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), chat_h),
                egui::Layout::left_to_right(egui::Align::Min),
                |ui| {
                    for i in 0..pane_count {
                        ui.allocate_ui_with_layout(
                            Vec2::new(
                                ui.available_width() / (pane_count - i) as f32,
                                chat_h,
                            ),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                self.draw_pane(ui, &state, i);
                            },
                        );
                    }
                },
            );
        });
    }
}

impl DiscordApp {
    fn select_channel(&mut self, state: &Arc<RwLock<AppState>>, id: String) {
        {
            let mut s = state.write();
            s.selected_channel_id = Some(id.clone());
            let idx = s.focused_pane.min(s.chat_panes.len().saturating_sub(1));
            if let Some(p) = s.chat_panes.get_mut(idx) {
                p.channel_id = Some(id.clone());
                p.scroll_to_bottom = true;
            }
        }
        self.request_history(&id);
    }

    fn draw_pane(&mut self, ui: &mut egui::Ui, state: &Arc<RwLock<AppState>>, pane_idx: usize) {
        let focused = state.read().focused_pane == pane_idx;
        let frame = egui::Frame::none()
            .fill(if focused {
                Color32::from_rgb(35, 36, 40)
            } else {
                Color32::from_rgb(30, 31, 34)
            })
            .stroke(egui::Stroke::new(
                1.0_f32,
                if focused {
                    Color32::from_rgb(88, 101, 242)
                } else {
                    Color32::from_rgb(50, 52, 56)
                },
            ))
            .inner_margin(6.0);
        frame.show(ui, |ui| {
            let (channel_id, channel_name) = {
                let s = state.read();
                let cid = s.chat_panes.get(pane_idx).and_then(|p| p.channel_id.clone());
                let name = cid
                    .as_ref()
                    .map(|id| s.channel_name(id))
                    .unwrap_or_else(|| "No channel".into());
                (cid, name)
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("# {channel_name}")).size(14.0).strong());
            });
            ui.separator();
            let Some(channel_id) = channel_id else {
                ui.label(RichText::new("Select a channel").color(Color32::GRAY));
                return;
            };
            let messages = state
                .read()
                .messages
                .get(&channel_id)
                .cloned()
                .unwrap_or_default();
            let available = ui.available_height() - 70.0;
            ScrollArea::vertical()
                .id_salt(format!("msgs-{pane_idx}-{channel_id}"))
                .stick_to_bottom(true)
                .max_height(available.max(40.0))
                .show(ui, |ui| {
                    for msg in &messages {
                        ui.horizontal_wrapped(|ui| {
                            let author = AppState::display_name(&msg.author);
                            let time = msg.timestamp.format("%H:%M").to_string();
                            let color = if msg.pending {
                                Color32::GRAY
                            } else {
                                Color32::from_rgb(88, 101, 242)
                            };
                            ui.label(RichText::new(&author).size(13.0).strong().color(color));
                            ui.label(
                                RichText::new(format!("  {time}"))
                                    .size(11.0)
                                    .color(Color32::GRAY),
                            );
                        });
                        if !msg.content.is_empty() {
                            ui.label(RichText::new(&msg.content).size(13.0));
                        }
                        ui.add_space(4.0);
                    }
                });
            ui.horizontal(|ui| {
                let mut draft = state
                    .read()
                    .chat_panes
                    .get(pane_idx)
                    .map(|p| p.draft.clone())
                    .unwrap_or_default();
                let response = ui.add(
                    egui::TextEdit::multiline(&mut draft)
                        .desired_width(ui.available_width() - 70.0)
                        .desired_rows(1)
                        .hint_text("Message…")
                        .id_salt(format!("input-{pane_idx}")),
                );
                if let Some(p) = state.write().chat_panes.get_mut(pane_idx) {
                    p.draft = draft.clone();
                }
                if response.gained_focus() {
                    state.write().focused_pane = pane_idx;
                }
                let send = ui.button(RichText::new("Send").strong()).clicked()
                    || (response.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift));
                if send && !draft.trim().is_empty() {
                    let content = draft.trim().to_string();
                    if let Some(p) = state.write().chat_panes.get_mut(pane_idx) {
                        p.draft.clear();
                    }
                    let st = Arc::clone(state);
                    let cid = channel_id.clone();
                    self.rt.spawn(async move {
                        send_message(st, cid, content).await;
                    });
                }
            });
        });
    }
}
