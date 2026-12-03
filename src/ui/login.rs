//! Login screen: QR (Remote Auth) primary, manual token fallback.

use crate::auth::{self, remote_auth, RemoteAuthEvent};
use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions, Vec2};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
enum Phase { Idle, Connecting, ShowQr, Scanned, Success, Error }

pub struct LoginScreen {
    phase: Phase,
    status: String,
    scanned_name: Option<String>,
    manual_token: String,
    show_manual: bool,
    result: Arc<Mutex<Option<Result<String, String>>>>,
    events: Arc<Mutex<Vec<RemoteAuthEvent>>>,
    qr_url: Option<String>,
    qr_texture: Option<TextureHandle>,
    pub completed_token: Option<String>,
}

impl LoginScreen {
    pub fn new() -> Self {
        let mut s = Self {
            phase: Phase::Idle,
            status: String::new(),
            scanned_name: None,
            manual_token: String::new(),
            show_manual: false,
            result: Arc::new(Mutex::new(None)),
            events: Arc::new(Mutex::new(Vec::new())),
            qr_url: None,
            qr_texture: None,
            completed_token: None,
        };
        if let Some(tok) = auth::load_token() {
            s.completed_token = Some(tok);
            s.phase = Phase::Success;
            s.status = "Welcome back — restoring session…".into();
        } else if let Ok(tok) = std::env::var("DISCORD_TOKEN") {
            if !tok.is_empty() {
                s.completed_token = Some(tok);
                s.phase = Phase::Success;
                s.status = "Using DISCORD_TOKEN from environment…".into();
            }
        }
        s
    }

    pub fn is_done(&self) -> bool { self.completed_token.is_some() }
    pub fn take_token(&mut self) -> Option<String> { self.completed_token.take() }

    /// Fresh login screen that ignores any stored token — used after logout
    /// so the user can sign in with a different account.
    pub fn new_fresh() -> Self {
        Self {
            phase: Phase::Idle,
            status: "Sign in with a different account".into(),
            scanned_name: None,
            manual_token: String::new(),
            show_manual: false,
            result: Arc::new(Mutex::new(None)),
            events: Arc::new(Mutex::new(Vec::new())),
            qr_url: None,
            qr_texture: None,
            completed_token: None,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        self.poll_events(ctx);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(30, 31, 34);
        visuals.window_fill = Color32::from_rgb(30, 31, 34);
        ctx.set_visuals(visuals);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(48.0);
                ui.heading(RichText::new("Rustcord").size(36.0).strong());
                ui.label(RichText::new("Sign in with Discord").size(15.0).color(Color32::from_rgb(148, 155, 164)));
                ui.add_space(20.0);

                match self.phase {
                    Phase::Idle => {
                        ui.label(RichText::new("Scan a QR code with the Discord mobile app.\nNo password is typed into Rustcord.").size(13.0).color(Color32::GRAY));
                        ui.add_space(16.0);
                        if ui.add(egui::Button::new(RichText::new("  Show QR code  ").size(16.0).strong()).min_size(Vec2::new(240.0, 42.0)).fill(Color32::from_rgb(88, 101, 242))).clicked() {
                            self.start_qr_login();
                        }
                    }
                    Phase::Connecting => { ui.spinner(); ui.label(&self.status); }
                    Phase::ShowQr | Phase::Scanned => {
                        if let Some(tex) = &self.qr_texture {
                            ui.image((tex.id(), Vec2::new(240.0, 240.0)));
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new("Open Discord on your phone → scan this code").size(13.0));
                        if let Some(name) = &self.scanned_name {
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("Logged in as {name} — confirm on phone")).size(14.0).color(Color32::from_rgb(35, 165, 90)));
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(&self.status).size(12.0).color(Color32::GRAY));
                        if ui.small_button("Cancel").clicked() {
                            self.phase = Phase::Idle;
                            self.qr_texture = None;
                            self.qr_url = None;
                            self.status.clear();
                        }
                    }
                    Phase::Success => {
                        ui.label(RichText::new(&self.status).size(14.0).color(Color32::from_rgb(35, 165, 90)));
                        ui.spinner();
                    }
                    Phase::Error => {
                        ui.colored_label(Color32::from_rgb(237, 66, 69), &self.status);
                        if ui.button("Try again").clicked() { self.phase = Phase::Idle; self.status.clear(); }
                    }
                }

                ui.add_space(28.0);
                ui.separator();
                ui.add_space(8.0);
                if ui.selectable_label(self.show_manual, "Advanced: sign in with token").clicked() {
                    self.show_manual = !self.show_manual;
                }
                if self.show_manual {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Paste a user token (power users only)").size(12.0).color(Color32::GRAY));
                    ui.add(egui::TextEdit::singleline(&mut self.manual_token).password(true).desired_width(360.0).hint_text("Token"));
                    if ui.button("Continue with token").clicked() {
                        let t = self.manual_token.trim().to_string();
                        if t.len() > 20 {
                            let _ = auth::save_token(&t);
                            self.completed_token = Some(t);
                            self.phase = Phase::Success;
                            self.status = "Signed in with token.".into();
                        } else {
                            self.phase = Phase::Error;
                            self.status = "Token looks too short.".into();
                        }
                    }
                }
            });
        });

        if matches!(self.phase, Phase::Connecting | Phase::ShowQr | Phase::Scanned) {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn start_qr_login(&mut self) {
        self.phase = Phase::Connecting;
        self.status = "Connecting to Discord…".into();
        self.scanned_name = None;
        self.qr_url = None;
        self.qr_texture = None;
        *self.result.lock().unwrap() = None;
        self.events.lock().unwrap().clear();
        let result = Arc::clone(&self.result);
        let events = Arc::clone(&self.events);
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(r) => r,
                Err(e) => { *result.lock().unwrap() = Some(Err(e.to_string())); return; }
            };
            let events2 = Arc::clone(&events);
            let res = rt.block_on(async move {
                remote_auth::run_remote_auth(move |ev| { events2.lock().unwrap().push(ev); }).await
            });
            *result.lock().unwrap() = Some(res.map_err(|e| e.to_string()));
        });
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        let batch: Vec<_> = { let mut g = self.events.lock().unwrap(); g.drain(..).collect() };
        for ev in batch {
            match ev {
                RemoteAuthEvent::Status(s) => self.status = s,
                RemoteAuthEvent::QrReady { url, .. } => {
                    self.qr_url = Some(url.clone());
                    self.phase = Phase::ShowQr;
                    if let Ok((rgba, w, h)) = remote_auth::qr_to_rgba(&url, 6) {
                        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                        self.qr_texture = Some(ctx.load_texture("login-qr", img, TextureOptions::NEAREST));
                    }
                }
                RemoteAuthEvent::UserScanned { username, discriminator, .. } => {
                    self.phase = Phase::Scanned;
                    self.scanned_name = Some(if discriminator == "0" { username } else { format!("{username}#{discriminator}") });
                }
                RemoteAuthEvent::Token(tok) => {
                    let _ = auth::save_token(&tok);
                    self.completed_token = Some(tok);
                    self.phase = Phase::Success;
                    self.status = "Login successful!".into();
                }
                RemoteAuthEvent::Error(e) => { self.phase = Phase::Error; self.status = e; }
            }
        }
        if let Ok(mut g) = self.result.lock() {
            if let Some(res) = g.take() {
                match res {
                    Ok(tok) => {
                        let _ = auth::save_token(&tok);
                        self.completed_token = Some(tok);
                        self.phase = Phase::Success;
                        self.status = "Login successful!".into();
                    }
                    Err(e) => {
                        if self.completed_token.is_none() {
                            self.phase = Phase::Error;
                            self.status = e;
                        }
                    }
                }
            }
        }
    }
}
