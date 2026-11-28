mod api;
mod auth;
mod state;
mod ui;
mod voice;

use eframe::egui;
use parking_lot::{Mutex, RwLock};
use state::AppState;
use std::sync::Arc;
use tokio::runtime::Runtime;
use ui::login::LoginScreen;

enum Stage {
    Login(LoginScreen),
    Main(ui::DiscordApp),
}

struct RootApp {
    stage: Stage,
    ctx_handle: Arc<Mutex<Option<egui::Context>>>,
    _rt: Option<Runtime>,
}

impl RootApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx_handle = Arc::new(Mutex::new(Some(cc.egui_ctx.clone())));
        let mut login = LoginScreen::new();
        if login.is_done() {
            if let Some(token) = login.take_token() {
                return Self::from_token(token, ctx_handle, cc);
            }
        }
        Self {
            stage: Stage::Login(login),
            ctx_handle,
            _rt: None,
        }
    }

    fn from_token(
        token: String,
        ctx_handle: Arc<Mutex<Option<egui::Context>>>,
        cc: &eframe::CreationContext<'_>,
    ) -> Self {
        let state = Arc::new(RwLock::new(AppState::new(token)));
        let rt = Runtime::new().expect("tokio runtime");
        let state_net = Arc::clone(&state);
        let ctx_net = Arc::clone(&ctx_handle);
        let handle = rt.handle().clone();
        std::thread::spawn(move || {
            handle.block_on(async move {
                if let Err(e) = api::gateway::run_gateway(state_net, ctx_net).await {
                    log::error!("Gateway terminated: {e}");
                }
            });
        });
        let app = ui::DiscordApp::new(Arc::clone(&state), cc);
        Self {
            stage: Stage::Main(app),
            ctx_handle,
            _rt: Some(rt),
        }
    }
}

impl eframe::App for RootApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        *self.ctx_handle.lock() = Some(ctx.clone());
        match &mut self.stage {
            Stage::Login(login) => {
                login.show(ctx);
                if login.is_done() {
                    if let Some(token) = login.take_token() {
                        let state = Arc::new(RwLock::new(AppState::new(token)));
                        let rt = Runtime::new().expect("tokio runtime");
                        let state_net = Arc::clone(&state);
                        let ctx_net = Arc::clone(&self.ctx_handle);
                        let handle = rt.handle().clone();
                        std::thread::spawn(move || {
                            handle.block_on(async move {
                                if let Err(e) =
                                    api::gateway::run_gateway(state_net, ctx_net).await
                                {
                                    log::error!("Gateway terminated: {e}");
                                }
                            });
                        });
                        let app = ui::DiscordApp::new_after_login(state);
                        self._rt = Some(rt);
                        self.stage = Stage::Main(app);
                    }
                }
            }
            Stage::Main(app) => app.update(ctx, frame),
        }
    }
}

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("Rustcord"),
        ..Default::default()
    };

    eframe::run_native(
        "Rustcord",
        options,
        Box::new(|cc| Ok(Box::new(RootApp::new(cc)))),
    )
}
