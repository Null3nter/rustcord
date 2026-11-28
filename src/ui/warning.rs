//! Mandatory launch disclaimer — cannot be dismissed without explicit accept.

use eframe::egui::{self, Color32, RichText, Vec2};

pub struct WarningScreen {
    accepted: bool,
}

impl WarningScreen {
    pub fn new() -> Self {
        Self { accepted: false }
    }

    pub fn is_accepted(&self) -> bool {
        self.accepted
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(22, 22, 24);
        visuals.window_fill = Color32::from_rgb(22, 22, 24);
        ctx.set_visuals(visuals);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.12);

                ui.heading(
                    RichText::new("⚠  WARNING")
                        .size(28.0)
                        .strong()
                        .color(Color32::from_rgb(240, 178, 50)),
                );
                ui.add_space(16.0);

                ui.label(
                    RichText::new("Rustcord is an unofficial third-party Discord client.")
                        .size(15.0)
                        .color(Color32::from_rgb(220, 221, 222)),
                );
                ui.add_space(20.0);

                ui.label(
                    RichText::new("As is, where is.")
                        .size(22.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Use at your own risk.")
                        .size(22.0)
                        .strong()
                        .color(Color32::from_rgb(237, 66, 69)),
                );

                ui.add_space(24.0);

                ui.group(|ui| {
                    ui.set_max_width(520.0);
                    ui.label(
                        RichText::new(
                            "• Not affiliated with or endorsed by Discord Inc.\n\
                             • Using unofficial clients may violate Discord’s Terms of Service\n\
                               and can result in account suspension or termination.\n\
                             • No warranty of any kind — fitness for a particular purpose,\n\
                               merchantability, or non-infringement is disclaimed.\n\
                             • You are solely responsible for any consequences of use.",
                        )
                        .size(13.0)
                        .color(Color32::from_rgb(148, 155, 164)),
                    );
                });

                ui.add_space(28.0);

                ui.label(
                    RichText::new("You must accept this disclaimer to continue.")
                        .size(13.0)
                        .color(Color32::GRAY),
                );
                ui.add_space(12.0);

                let accept = ui.add_sized(
                    Vec2::new(320.0, 44.0),
                    egui::Button::new(
                        RichText::new("I understand — continue at my own risk")
                            .size(15.0)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(88, 101, 242)),
                );

                if accept.clicked() {
                    self.accepted = true;
                }
            });
        });
    }
}
