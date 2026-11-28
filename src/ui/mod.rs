//! Discord UI: split-focus, images, members, sticky notes.
use crate::api::gateway::{load_channel_history, send_message};
use crate::state::{AppState, OpenImage, StickyNote, User};
use eframe::egui::{self, Color32, RichText, ScrollArea, TextureHandle, TextureOptions, Vec2};
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const STICKY_COLORS: [Color32; 6] = [
    Color32::from_rgb(255, 243, 150), Color32::from_rgb(180, 230, 255),
    Color32::from_rgb(200, 255, 200), Color32::from_rgb(255, 200, 220),
    Color32::from_rgb(220, 200, 255), Color32::from_rgb(255, 210, 170),
];

pub struct DiscordApp {
    state: Arc<RwLock<AppState>>,
    last_history_request: Option<String>,
    image_textures: HashMap<String, TextureHandle>,
    pending_fetches: HashSet<String>,
}

impl DiscordApp {
    pub fn new(state: Arc<RwLock<AppState>>, _cc: &eframe::CreationContext<'_>) -> Self {
        Self { state, last_history_request: None, image_textures: HashMap::new(), pending_fetches: HashSet::new() }
    }

    fn request_history(&mut self, channel_id: &str) {
        let needs = {
            let s = self.state.read();
            !s.messages.contains_key(channel_id) || s.messages.get(channel_id).map(|m| m.is_empty()).unwrap_or(true)
        };
        if needs && self.last_history_request.as_deref() != Some(channel_id) {
            self.last_history_request = Some(channel_id.to_string());
            let st = Arc::clone(&self.state);
            let id = channel_id.to_string();
            tokio::spawn(async move { load_channel_history(st, id, None).await; });
        }
    }

    fn spawn_image_fetch(&mut self, url: String) {
        if self.pending_fetches.contains(&url) { return; }
        self.pending_fetches.insert(url.clone());
        let st = Arc::clone(&self.state);
        tokio::spawn(async move {
            match fetch_image(&url).await {
                Ok((rgba, w, h)) => {
                    if let Some(img) = st.write().open_images.iter_mut().find(|i| i.url == url) {
                        img.rgba = Some(rgba); img.width = w; img.height = h; img.loading = false;
                    }
                }
                Err(e) => {
                    if let Some(img) = st.write().open_images.iter_mut().find(|i| i.url == url) {
                        img.loading = false; img.error = Some(e);
                    }
                }
            }
        });
    }
}

async fn fetch_image(url: &str) -> Result<(Vec<u8>, u32, u32), String> {
    let bytes = reqwest::Client::new().get(url).send().await.map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((rgba.into_raw(), w, h))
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

        egui::TopBottomPanel::top("toolbar").exact_height(36.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Rustcord").strong());
                ui.separator();
                ui.label("Split:");
                for n in 1..=4 {
                    let cur = state.read().chat_panes.len();
                    if ui.selectable_label(cur == n, format!("{n}")).clicked() { state.write().ensure_pane_count(n); }
                }
                ui.separator();
                if ui.button("📌 Sticky").clicked() { state.write().add_sticky(); }
                let m = state.read().show_member_list;
                if ui.selectable_label(m, "👥 Members").clicked() { state.write().show_member_list = !m; }
                let f = state.read().friends_on_top;
                if ui.selectable_label(f, "⭐ Friends top").clicked() { state.write().friends_on_top = !f; }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (status, connected) = { let s = state.read(); (s.status.clone(), s.connected) };
                    let c = if connected { Color32::from_rgb(35, 165, 90) } else { Color32::from_rgb(237, 66, 69) };
                    ui.label(RichText::new(status).size(11.0).color(Color32::GRAY));
                    ui.label(RichText::new(if connected { "● Online" } else { "○ Offline" }).size(11.0).color(c));
                });
            });
        });

        egui::SidePanel::left("rail").exact_width(68.0).resizable(false).show_separator_line(false).show(ctx, |ui| {
            ui.add_space(8.0);
            let home = state.read().selected_guild_id.is_none();
            let btn = ui.add_sized([52.0, 52.0], egui::Button::new(RichText::new("🏠").size(22.0))
                .fill(if home { Color32::from_rgb(88, 101, 242) } else { Color32::from_rgb(43, 45, 49) }).rounding(16.0));
            if btn.clicked() { let mut s = state.write(); s.selected_guild_id = None; s.selected_channel_id = None; }
            ui.separator();
            ScrollArea::vertical().show(ui, |ui| {
                let guilds: Vec<_> = state.read().guilds.iter().map(|g| (g.id.clone(), g.name.clone())).collect();
                for (id, name) in guilds {
                    let sel = state.read().selected_guild_id.as_deref() == Some(&id);
                    let letter = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
                    let b = ui.add_sized([52.0, 52.0], egui::Button::new(RichText::new(letter).size(18.0).strong())
                        .fill(if sel { Color32::from_rgb(88, 101, 242) } else { Color32::from_rgb(43, 45, 49) }).rounding(16.0));
                    if b.clicked() { let mut s = state.write(); s.selected_guild_id = Some(id); s.selected_channel_id = None; }
                    b.on_hover_text(&name);
                    ui.add_space(4.0);
                }
            });
        });

        egui::SidePanel::left("sidebar").exact_width(240.0).resizable(true).show(ctx, |ui| {
            ui.add_space(8.0);
            let sg = state.read().selected_guild_id.clone();
            if sg.is_none() {
                ui.heading(RichText::new("Direct Messages").size(16.0));
                ui.separator();
                ScrollArea::vertical().show(ui, |ui| {
                    let chans: Vec<_> = {
                        let s = state.read();
                        s.private_channels.iter().map(|pc| {
                            let name = if pc.r#type == 3 {
                                pc.name.clone().unwrap_or_else(|| pc.recipients.iter().map(AppState::display_name).collect::<Vec<_>>().join(", "))
                            } else {
                                pc.recipients.first().map(AppState::display_name).unwrap_or_else(|| "Unknown".into())
                            };
                            (pc.id.clone(), name)
                        }).collect()
                    };
                    for (id, name) in chans {
                        let sel = state.read().selected_channel_id.as_deref() == Some(&id);
                        let r = ui.selectable_label(sel, format!("  {name}"));
                        if r.clicked() { self.select_channel(&state, id.clone()); }
                        r.context_menu(|ui| {
                            if ui.button("Open in new pane").clicked() {
                                let mut s = state.write();
                                if s.chat_panes.len() < 4 {
                                    s.chat_panes.push(crate::state::ChatPane { channel_id: Some(id.clone()), draft: String::new(), scroll_to_bottom: true });
                                }
                                ui.close_menu();
                            }
                        });
                    }
                });
            } else {
                let gname = state.read().guilds.iter().find(|g| Some(&g.id) == sg.as_ref()).map(|g| g.name.clone()).unwrap_or_else(|| "Server".into());
                ui.heading(RichText::new(&gname).size(15.0).strong());
                ui.separator();
                ScrollArea::vertical().show(ui, |ui| {
                    let channels = {
                        let s = state.read();
                        s.guilds.iter().find(|g| Some(&g.id) == sg.as_ref()).map(|g| {
                            let mut chs = g.channels.clone(); chs.sort_by_key(|c| c.position.unwrap_or(0)); chs
                        }).unwrap_or_default()
                    };
                    for ch in channels {
                        if ch.r#type == 4 {
                            ui.label(RichText::new(ch.name.as_deref().unwrap_or("CATEGORY").to_uppercase()).size(11.0).color(Color32::GRAY));
                            continue;
                        }
                        let prefix = match ch.r#type { 0 | 5 => "#", 2 => "🔊", _ => "•" };
                        let name = ch.name.unwrap_or_else(|| "unknown".into());
                        let sel = state.read().selected_channel_id.as_deref() == Some(&ch.id);
                        let r = ui.selectable_label(sel, format!("  {prefix} {name}"));
                        if r.clicked() && (ch.r#type == 0 || ch.r#type == 5) { self.select_channel(&state, ch.id.clone()); }
                        r.context_menu(|ui| {
                            if ui.button("Open in new pane").clicked() {
                                let mut s = state.write();
                                if s.chat_panes.len() < 4 {
                                    s.chat_panes.push(crate::state::ChatPane { channel_id: Some(ch.id.clone()), draft: String::new(), scroll_to_bottom: true });
                                }
                                ui.close_menu();
                            }
                        });
                    }
                });
            }
        });

        if state.read().show_member_list {
            egui::SidePanel::right("members").exact_width(220.0).resizable(true).show(ctx, |ui| {
                self.draw_members(ui, &state);
            });
        }

        egui::TopBottomPanel::bottom("user_bar").exact_height(48.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(12.0);
                let name = state.read().user.as_ref().map(AppState::display_name).unwrap_or_else(|| "…".into());
                ui.label(RichText::new(name).strong());
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let pane_count = state.read().chat_panes.len();
            let show_imgs = state.read().show_image_area && !state.read().open_images.is_empty();
            let image_h = if show_imgs { 220.0 } else { 0.0 };
            let chat_h = (ui.available_height() - image_h).max(120.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), chat_h), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                for i in 0..pane_count {
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width() / (pane_count - i) as f32, chat_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        self.draw_pane(ui, &state, i, ctx);
                    });
                }
            });
            if show_imgs {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Images").strong());
                    if ui.small_button("Clear all").clicked() { state.write().open_images.clear(); self.image_textures.clear(); }
                });
                ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for img in state.read().open_images.clone() { self.draw_image(ui, ctx, &img); }
                    });
                });
            }
        });

        self.draw_stickies(ctx, &state);
        if state.read().open_images.iter().any(|i| i.loading) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

impl DiscordApp {
    fn select_channel(&mut self, state: &Arc<RwLock<AppState>>, id: String) {
        {
            let mut s = state.write();
            s.selected_channel_id = Some(id.clone());
            let idx = s.focused_pane.min(s.chat_panes.len().saturating_sub(1));
            if let Some(p) = s.chat_panes.get_mut(idx) { p.channel_id = Some(id.clone()); p.scroll_to_bottom = true; }
        }
        self.request_history(&id);
    }

    fn draw_pane(&mut self, ui: &mut egui::Ui, state: &Arc<RwLock<AppState>>, pane_idx: usize, _ctx: &egui::Context) {
        let focused = state.read().focused_pane == pane_idx;
        let frame = egui::Frame::none().fill(if focused { Color32::from_rgb(35, 36, 40) } else { Color32::from_rgb(30, 31, 34) })
            .stroke(egui::Stroke::new(1.0, if focused { Color32::from_rgb(88, 101, 242) } else { Color32::from_rgb(50, 52, 56) })).inner_margin(6.0);
        frame.show(ui, |ui| {
            let (channel_id, channel_name) = {
                let s = state.read();
                let cid = s.chat_panes.get(pane_idx).and_then(|p| p.channel_id.clone());
                let name = cid.as_ref().map(|id| s.channel_name(id)).unwrap_or_else(|| "No channel".into());
                (cid, name)
            };
            ui.horizontal(|ui| {
                if ui.add(egui::Label::new(RichText::new(format!("# {channel_name}")).size(14.0).strong())).clicked() {
                    state.write().focused_pane = pane_idx;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pane_idx > 0 && ui.small_button("✕").clicked() {
                        let mut s = state.write();
                        if s.chat_panes.len() > 1 {
                            s.chat_panes.remove(pane_idx);
                            if s.focused_pane >= s.chat_panes.len() { s.focused_pane = s.chat_panes.len() - 1; }
                        }
                    }
                });
            });
            ui.separator();
            let Some(channel_id) = channel_id else {
                ui.label(RichText::new("Select a channel or right-click → Open in new pane").color(Color32::GRAY));
                return;
            };
            let messages = state.read().messages.get(&channel_id).cloned().unwrap_or_default();
            let available = ui.available_height() - 70.0;
            ScrollArea::vertical().id_salt(format!("msgs-{pane_idx}-{channel_id}")).stick_to_bottom(true).max_height(available.max(40.0)).show(ui, |ui| {
                for msg in &messages {
                    ui.horizontal_wrapped(|ui| {
                        let author = state.read().display_name_local(&msg.author);
                        let time = msg.timestamp.format("%H:%M").to_string();
                        let color = if msg.pending { Color32::GRAY } else { Color32::from_rgb(88, 101, 242) };
                        ui.label(RichText::new(&author).size(13.0).strong().color(color));
                        ui.label(RichText::new(format!("  {time}")).size(11.0).color(Color32::GRAY));
                    });
                    if !msg.content.is_empty() { ui.label(RichText::new(&msg.content).size(13.0)); }
                    for att in &msg.attachments {
                        if AppState::is_image_attachment(att) {
                            if ui.link(format!("🖼 {}", att.filename)).clicked() {
                                state.write().open_image_viewer(att);
                                self.spawn_image_fetch(att.url.clone());
                            }
                        } else {
                            ui.hyperlink_to(format!("📎 {}", att.filename), &att.url);
                        }
                    }
                    ui.add_space(4.0);
                }
            });
            ui.horizontal(|ui| {
                let mut draft = state.read().chat_panes.get(pane_idx).map(|p| p.draft.clone()).unwrap_or_default();
                let response = ui.add(egui::TextEdit::multiline(&mut draft).desired_width(ui.available_width() - 70.0).desired_rows(1).hint_text("Message…").id_salt(format!("input-{pane_idx}")));
                if let Some(p) = state.write().chat_panes.get_mut(pane_idx) { p.draft = draft.clone(); }
                if response.gained_focus() { state.write().focused_pane = pane_idx; }
                let send = ui.button(RichText::new("Send").strong()).clicked()
                    || (response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift));
                if send && !draft.trim().is_empty() {
                    let content = draft.trim().to_string();
                    if let Some(p) = state.write().chat_panes.get_mut(pane_idx) { p.draft.clear(); }
                    let st = Arc::clone(state);
                    let cid = channel_id.clone();
                    tokio::spawn(async move { send_message(st, cid, content).await; });
                }
            });
        });
    }

    fn draw_image(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, img: &OpenImage) {
        ui.group(|ui| {
            ui.set_max_width(280.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&img.filename).size(11.0));
                if ui.small_button("✕").clicked() {
                    self.state.write().open_images.retain(|i| i.url != img.url);
                    self.image_textures.remove(&img.url);
                }
            });
            if img.loading {
                ui.spinner();
                self.spawn_image_fetch(img.url.clone());
            } else if let Some(err) = &img.error {
                ui.colored_label(Color32::RED, err);
            } else if let Some(rgba) = &img.rgba {
                if !self.image_textures.contains_key(&img.url) {
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], rgba);
                    let tex = ctx.load_texture(format!("img-{}", img.id), ci, TextureOptions::LINEAR);
                    self.image_textures.insert(img.url.clone(), tex);
                }
                if let Some(tex) = self.image_textures.get(&img.url) {
                    let max = 240.0_f32;
                    let scale = (max / img.width as f32).min(max / img.height as f32).min(1.0);
                    ui.image((tex.id(), Vec2::new(img.width as f32 * scale, img.height as f32 * scale)));
                }
            }
        });
    }

    fn draw_members(&mut self, ui: &mut egui::Ui, state: &Arc<RwLock<AppState>>) {
        ui.heading(RichText::new("Members").size(14.0));
        ui.separator();
        let (pinned, friends, others) = {
            let s = state.read();
            let mut users: Vec<User> = Vec::new();
            if let Some(cid) = &s.selected_channel_id {
                if let Some(pc) = s.private_channels.iter().find(|c| &c.id == cid) {
                    users.extend(pc.recipients.clone());
                }
            }
            for msgs in s.messages.values() {
                for m in msgs { users.push(m.author.clone()); }
            }
            users.sort_by(|a, b| a.id.cmp(&b.id));
            users.dedup_by(|a, b| a.id == b.id);
            let mut pinned = Vec::new();
            let mut friends = Vec::new();
            let mut others = Vec::new();
            for u in users {
                if s.pinned_member_ids.contains(&u.id) { pinned.push(u); }
                else if s.friend_ids.contains(&u.id) { friends.push(u); }
                else { others.push(u); }
            }
            (pinned, friends, others)
        };
        ScrollArea::vertical().show(ui, |ui| {
            if !pinned.is_empty() {
                ui.label(RichText::new("PINNED").size(11.0).color(Color32::from_rgb(250, 166, 26)));
                for u in &pinned { self.member_row(ui, state, u, true); }
            }
            if state.read().friends_on_top && !friends.is_empty() {
                ui.label(RichText::new("FRIENDS").size(11.0).color(Color32::from_rgb(35, 165, 90)));
                for u in &friends { self.member_row(ui, state, u, false); }
            }
            ui.label(RichText::new("MEMBERS").size(11.0).color(Color32::GRAY));
            for u in &others { self.member_row(ui, state, u, false); }
            if !state.read().friends_on_top {
                for u in &friends { self.member_row(ui, state, u, false); }
            }
        });
    }

    fn member_row(&mut self, ui: &mut egui::Ui, state: &Arc<RwLock<AppState>>, user: &User, is_pinned: bool) {
        let name = state.read().display_name_local(user);
        let mark = if is_pinned { "📌 " } else { "" };
        let r = ui.selectable_label(false, format!("{mark}{name}"));
        r.context_menu(|ui| {
            let pinned = state.read().pinned_member_ids.contains(&user.id);
            if pinned {
                if ui.button("Unpin").clicked() { state.write().pinned_member_ids.remove(&user.id); ui.close_menu(); }
            } else if ui.button("Pin to top").clicked() {
                state.write().pinned_member_ids.insert(user.id.clone()); ui.close_menu();
            }
            let is_f = state.read().friend_ids.contains(&user.id);
            if is_f {
                if ui.button("Unmark friend").clicked() { state.write().friend_ids.remove(&user.id); ui.close_menu(); }
            } else if ui.button("Mark as friend").clicked() {
                state.write().friend_ids.insert(user.id.clone()); ui.close_menu();
            }
        });
    }

    fn draw_stickies(&mut self, ctx: &egui::Context, state: &Arc<RwLock<AppState>>) {
        let notes: Vec<StickyNote> = state.read().sticky_notes.clone();
        for note in notes {
            if !note.open { continue; }
            let mut open = note.open;
            let color = STICKY_COLORS[note.color_idx % STICKY_COLORS.len()];
            let mut title = note.title.clone();
            let mut body = note.body.clone();
            egui::Window::new(format!("sticky-{}", note.id))
                .id(egui::Id::new(format!("sticky-{}", note.id)))
                .open(&mut open)
                .default_size([220.0, 160.0])
                .frame(egui::Frame::window(&ctx.style()).fill(color).stroke(egui::Stroke::new(1.0, Color32::from_rgb(80, 80, 60))))
                .show(ctx, |ui| {
                    ui.visuals_mut().override_text_color = Some(Color32::from_rgb(30, 30, 20));
                    ui.add(egui::TextEdit::singleline(&mut title).desired_width(ui.available_width()).text_color(Color32::from_rgb(20, 20, 10)));
                    ui.add(egui::TextEdit::multiline(&mut body).desired_width(ui.available_width()).desired_rows(6).text_color(Color32::from_rgb(20, 20, 10)));
                    if ui.small_button("🗑 Delete").clicked() { state.write().sticky_notes.retain(|n| n.id != note.id); }
                });
            if let Some(n) = state.write().sticky_notes.iter_mut().find(|n| n.id == note.id) {
                n.open = open; n.title = title; n.body = body;
            }
        }
    }
}
