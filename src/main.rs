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
use ui::warning::WarningScreen;

enum Stage {
    /// Mandatory disclaimer — must accept before anything else
    Warning(WarningScreen),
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
        // Always start on the warning screen — cannot be skipped
        Self {
            stage: Stage::Warning(WarningScreen::new()),
            ctx_handle,
            _rt: None,
        }
    }

    fn start_login(&mut self) {
        let mut login = LoginScreen::new();
        if login.is_done() {
            if let Some(token) = login.take_token() {
                self.enter_main(token);
                return;
            }
        }
        self.stage = Stage::Login(login);
    }

    fn enter_main(&mut self, token: String) {
        let state = Arc::new(RwLock::new(AppState::new(token)));
        let rt = Runtime::new().expect("tokio runtime");
        let state_net = Arc::clone(&state);
        let ctx_net = Arc::clone(&self.ctx_handle);
        let handle = rt.handle().clone();
        std::thread::spawn(move || {
            handle.block_on(async move {
                if let Err(e) = api::gateway::run_gateway(state_net, ctx_net).await {
                    log::error!("Gateway terminated: {e}");
                }
            });
        });
        let app = ui::DiscordApp::new_after_login(state);
        self._rt = Some(rt);
        self.stage = Stage::Main(app);
    }
}

impl eframe::App for RootApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        *self.ctx_handle.lock() = Some(ctx.clone());
        match &mut self.stage {
            Stage::Warning(w) => {
                w.show(ctx);
                if w.is_accepted() {
                    self.start_login();
                }
            }
            Stage::Login(login) => {
                login.show(ctx);
                if login.is_done() {
                    if let Some(token) = login.take_token() {
                        self.enter_main(token);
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
