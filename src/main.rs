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
    rt_handle: Option<tokio::runtime::Handle>,
    net: Option<(
        Runtime,
        std::thread::JoinHandle<()>,
        Arc<RwLock<AppState>>,
    )>,
}

impl Drop for RootApp {
    fn drop(&mut self) {
        // Best-effort cleanup if the window is closed while logged in.
        if let Some((rt, _, state)) = self.net.take() {
            state.write().logout_requested = true;
            rt.shutdown_background();
        }
    }
}

impl RootApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx_handle = Arc::new(Mutex::new(Some(cc.egui_ctx.clone())));
        // Always start on the warning screen — cannot be skipped
        Self {
            stage: Stage::Warning(WarningScreen::new()),
            ctx_handle,
            rt_handle: None,
            net: None,
        }
    }

    fn start_login(&mut self) {
        // If a token is already stored, skip straight into the app.
        if let Some(token) = crate::auth::load_token() {
            self.enter_main(token);
            return;
        }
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
        self.rt_handle = Some(handle.clone());
        let joiner = std::thread::spawn(move || {
            handle.block_on(async move {
                if let Err(e) = api::gateway::run_gateway(state_net, ctx_net).await {
                    log::error!("Gateway terminated: {e}");
                }
            });
        });
        let app = ui::DiscordApp::new_after_login(Arc::clone(&state), handle);
        self.net = Some((rt, joiner, state));
        self.stage = Stage::Main(app);
    }

    /// Tear down the network runtime, forget the saved token and go back to
    /// the login screen so another account can be used without restarting.
    fn do_logout(&mut self) {
        if let Some((rt, joiner, state)) = self.net.take() {
            state.write().logout_requested = true;
            rt.shutdown_background();
            let _ = joiner; // don't block the UI thread on the gateway task
        }
        self.rt_handle = None;
        crate::auth::clear_token();
        self.stage = Stage::Login(LoginScreen::new_fresh());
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
            Stage::Main(app) => {
                app.update(ctx, frame);
                if app.logout_requested.take() {
                    self.do_logout();
                }
            }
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
