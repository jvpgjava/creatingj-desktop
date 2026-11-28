use creatingj_settings::{Rgb, StudioSettings, ThemeKind};
use creatingj_telemetry::LatencyTracker;
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontId, Frame, Layout, Margin, RichText,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use std::path::PathBuf;
use std::time::Instant;

pub const TAGLINE: &str = "Não existe limite para sua imaginação.";
const MASCOT_PNG: &[u8] = include_bytes!("../../../assets/creatingj-mascot.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Search,
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Terminal,
    Problems,
    Output,
}

pub struct DecodedMascot {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn decode_mascot_png() -> Result<DecodedMascot, String> {
    let img = image::load_from_memory_with_format(MASCOT_PNG, image::ImageFormat::Png)
        .map_err(|err| format!("Falha ao decodificar mascote CreatingJ: {err}"))?;
    let resized = img.resize(256, 256, image::imageops::FilterType::Triangle);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedMascot {
        width: width as usize,
        height: height as usize,
        rgba: rgba.into_raw(),
    })
}

pub fn build_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory_with_format(MASCOT_PNG, image::ImageFormat::Png).ok()?;
    let small = img.resize_exact(64, 64, image::imageops::FilterType::Triangle);
    let rgba = small.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

pub struct StudioShellApp {
    settings: StudioSettings,
    workspace_path: Option<PathBuf>,
    sidebar_tab: SidebarTab,
    bottom_tab: BottomTab,
    mascot_texture: Option<TextureHandle>,
    frame_tracker: LatencyTracker,
    applied_theme: Option<ThemeKind>,
}

impl StudioShellApp {
    pub fn new(settings: StudioSettings, workspace_path: Option<PathBuf>) -> Self {
        Self {
            settings,
            workspace_path,
            sidebar_tab: SidebarTab::Explorer,
            bottom_tab: BottomTab::Terminal,
            mascot_texture: None,
            frame_tracker: LatencyTracker::new(120),
            applied_theme: None,
        }
    }

    fn ensure_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme == Some(self.settings.theme) {
            return;
        }
        let palette = self.settings.theme.palette();
        let mut visuals = match self.settings.theme {
            ThemeKind::Dark => egui::Visuals::dark(),
            ThemeKind::Light => egui::Visuals::light(),
        };

        visuals.panel_fill = to_color(palette.bg_panel);
        visuals.window_fill = to_color(palette.bg_app);
        visuals.extreme_bg_color = to_color(palette.bg_editor);
        visuals.faint_bg_color = to_color(palette.bg_elevated);
        visuals.widgets.noninteractive.bg_fill = to_color(palette.bg_panel);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, to_color(palette.border));
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, to_color(palette.text_primary));
        visuals.widgets.inactive.bg_fill = to_color(palette.bg_elevated);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, to_color(palette.border));
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, to_color(palette.accent));
        visuals.selection.bg_fill = to_color(palette.accent).linear_multiply(0.28);
        visuals.selection.stroke = Stroke::new(1.0, to_color(palette.accent));

        ctx.set_visuals(visuals);
        self.applied_theme = Some(self.settings.theme);
    }

    fn ensure_mascot_texture(&mut self, ctx: &egui::Context) {
        if self.mascot_texture.is_some() {
            return;
        }
        if let Ok(decoded) = decode_mascot_png() {
            let color_image =
                ColorImage::from_rgba_unmultiplied([decoded.width, decoded.height], &decoded.rgba);
            let handle = ctx.load_texture("creatingj-mascot", color_image, TextureOptions::LINEAR);
            self.mascot_texture = Some(handle);
        }
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let workspace_label = self
            .workspace_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Nenhum workspace aberto");

        egui::Panel::top("creatingj_top_bar")
            .exact_size(34.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::symmetric(10, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("CreatingJ Studio")
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.separator();
                    ui.label(RichText::new(workspace_label).color(to_color(palette.text_muted)));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let theme_label = match self.settings.theme {
                            ThemeKind::Dark => "Tema: Dark",
                            ThemeKind::Light => "Tema: Light",
                        };
                        if ui.button(theme_label).clicked() {
                            self.settings.theme = self.settings.theme.toggled();
                        }
                        if ui
                            .selectable_label(self.settings.show_ai_panel, "IA")
                            .clicked()
                        {
                            self.settings.show_ai_panel = !self.settings.show_ai_panel;
                        }
                        if ui
                            .selectable_label(self.settings.show_bottom_panel, "Terminal")
                            .clicked()
                        {
                            self.settings.show_bottom_panel = !self.settings.show_bottom_panel;
                        }
                        if ui
                            .selectable_label(self.settings.show_sidebar, "Explorer")
                            .clicked()
                        {
                            self.settings.show_sidebar = !self.settings.show_sidebar;
                        }
                    });
                });
            });
    }

    fn render_status_bar(&self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        egui::Panel::bottom("creatingj_status_bar")
            .exact_size(24.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::symmetric(10, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("Offline-ready")
                            .small()
                            .color(to_color(palette.success)),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new("Modo reativo (0% CPU idle)")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "Frame: {:.2} ms | UTF-8 | LF",
                                self.frame_tracker.last_ms()
                            ))
                            .small()
                            .color(to_color(palette.text_muted)),
                        );
                    });
                });
            });
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_sidebar {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::left("creatingj_sidebar")
            .default_size(230.0)
            .min_size(170.0)
            .max_size(420.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Explorer, "Arquivos");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Search, "Busca");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Git, "Git");
                });
                ui.separator();

                match self.sidebar_tab {
                    SidebarTab::Explorer => {
                        ui.label(
                            RichText::new("Árvore lazy de workspace (F2)")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                    SidebarTab::Search => {
                        ui.label(
                            RichText::new("Busca incremental local (F2)")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                    SidebarTab::Git => {
                        ui.label(
                            RichText::new("Status e diff Git (F5)")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                }
            });
    }

    fn render_ai_panel(&self, ui: &mut egui::Ui) {
        if !self.settings.show_ai_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::right("creatingj_ai_panel")
            .default_size(300.0)
            .min_size(220.0)
            .max_size(520.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(10)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Assistente CreatingJ")
                        .strong()
                        .color(to_color(palette.text_primary)),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "O editor funciona 100% offline. O chat IA e as aprovações do agente se conectam ao backend CreatingJ somente quando você autenticar via PKCE (F6/F7).",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
            });
    }

    fn render_bottom_panel(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_bottom_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::bottom("creatingj_bottom_panel")
            .default_size(170.0)
            .min_size(100.0)
            .resizable(true)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Terminal, "Terminal");
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Problems, "Problemas");
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Output, "Saída");
                });
                ui.separator();
                let placeholder = match self.bottom_tab {
                    BottomTab::Terminal => "PTY local isolado sob demanda (F5).",
                    BottomTab::Problems => "Diagnósticos LSP em tempo real (F4).",
                    BottomTab::Output => "Logs redigidos sem segredos.",
                };
                ui.label(
                    RichText::new(placeholder)
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            });
    }

    fn render_center_workspace(&self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_editor))
                    .inner_margin(Margin::same(24)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(32.0);
                    if let Some(tex) = &self.mascot_texture {
                        ui.image((tex.id(), Vec2::splat(112.0)));
                        ui.add_space(12.0);
                    }
                    ui.label(
                        RichText::new("CreatingJ Studio")
                            .font(FontId::proportional(24.0))
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(TAGLINE)
                            .font(FontId::proportional(14.0))
                            .color(to_color(palette.text_muted)),
                    );
                    ui.add_space(20.0);

                    Frame::new()
                        .fill(to_color(palette.bg_panel))
                        .stroke(Stroke::new(1.0, to_color(palette.border)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            ui.set_max_width(480.0);
                            ui.label(
                                RichText::new("Fundação F0 — Arquitetura Ultra-Leve em Rust")
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    "• Renderização reativa (egui + glow): zero redraw contínuo em repouso\n• Sem Electron, sem Chromium, sem chaves de IA embutidas\n• Próxima etapa: F1 — Núcleo de Text Buffer (Rope), Undo/Redo e Viewport virtualizado",
                                )
                                .color(to_color(palette.text_primary)),
                            );
                        });
                });
            });
    }
}

impl eframe::App for StudioShellApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let start = Instant::now();
        let ctx = ui.ctx().clone();
        self.ensure_theme(&ctx);
        self.ensure_mascot_texture(&ctx);

        self.render_top_bar(ui);
        self.render_status_bar(ui);
        self.render_sidebar(ui);
        self.render_ai_panel(ui);
        self.render_bottom_panel(ui);
        self.render_center_workspace(ui);

        self.frame_tracker.record(start.elapsed());
    }
}

fn to_color(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_embedded_creatingj_mascot_png() {
        let decoded = decode_mascot_png().expect("mascot PNG must decode cleanly");
        assert!(decoded.width > 0 && decoded.width <= 256);
        assert!(decoded.height > 0 && decoded.height <= 256);
        assert_eq!(decoded.rgba.len(), decoded.width * decoded.height * 4);
    }

    #[test]
    fn builds_window_icon_cleanly() {
        let icon = build_window_icon().expect("window icon must build");
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
    }
}
