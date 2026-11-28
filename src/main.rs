mod api;
mod state;
mod ui;
mod voice;

use eframe::egui;
use state::AppState;
use std::sync::Arc;
use parking_lot::RwLock;
use tokio::runtime::Runtime;

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let token = std::env::var("DISCORD_TOKEN").unwrap_or_else(|_| {
        eprintln!("DISCORD_TOKEN environment variable is required.");
        eprintln!("Export your Discord user token and re-run.");
        std::process::exit(1);
    });

    // Shared application state
    let state = Arc::new(RwLock::new(AppState::new(token.clone())));

    // Dedicated tokio runtime running in a background thread
    let rt = Runtime::new().expect("failed to create tokio runtime");
    let _enter = rt.enter();

    // Clone for the network task
    let state_net = Arc::clone(&state);
    let ctx_handle = Arc::new(parking_lot::Mutex::new(None::<egui::Context>));

    // Spawn the main Gateway + network loop
    let ctx_for_net = Arc::clone(&ctx_handle);
    std::thread::spawn(move || {
        rt.block_on(async move {
            if let Err(e) = api::gateway::run_gateway(state_net, ctx_for_net).await {
                log::error!("Gateway terminated: {e}");
            }
        });
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("Rustcord"),
        ..Default::default()
    };

    let state_ui = Arc::clone(&state);
    let ctx_store = Arc::clone(&ctx_handle);

    eframe::run_native(
        "Rustcord",
        options,
        Box::new(move |cc| {
            // Store the egui context so network tasks can request repaints
            *ctx_store.lock() = Some(cc.egui_ctx.clone());
            Ok(Box::new(ui::DiscordApp::new(state_ui, cc)))
        }),
    )
}
