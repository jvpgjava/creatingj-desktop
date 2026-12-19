use crate::to_color;
use creatingj_settings::{ThemeKind, ThemePalette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Margin, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, StrokeKind, TextStyle, pos2,
    vec2,
};
use std::fs;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailIcon {
    Explorer,
    Outline,
    Search,
    Git,
    HttpClient,
    Database,
    DevSuite,
    Debug,
    Terminal,
    Ai,
    Tasks,
    FolderOpen,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmallIcon {
    Refresh,
    NewFile,
    NewFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockToggleKind {
    LeftSidebar,
    BottomPanel,
    RightAi,
}

/// Returns a true Semibold UI font (`seguisb.ttf` on Windows, `NotoSans-SemiBold` on Linux)
/// so headings, active tabs, and primary actions have real typographic hierarchy.
pub fn ds_semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Seamless architectural panel container (Zed × Cursor × Linear flush chrome).
pub fn ds_island_frame(palette: ThemePalette, is_editor: bool, pad: i8) -> Frame {
    Frame::new()
        .fill(to_color(if is_editor {
            palette.bg_editor
        } else {
            palette.bg_panel
        }))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(pad))
}

/// VS Code Dark Modern top-right dock visibility toggle icon (Left / Bottom / Right).
pub fn ds_dock_toggle_button(
    ui: &mut egui::Ui,
    kind: DockToggleKind,
    active: bool,
    tooltip: &str,
    palette: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(5), to_color(palette.bg_elevated));
        }
        let col = if active {
            to_color(palette.text_primary)
        } else if resp.hovered() {
            to_color(palette.text_primary).linear_multiply(0.85)
        } else {
            to_color(palette.text_muted)
        };
        let box_rect = Rect::from_center_size(rect.center(), vec2(14.0, 12.0));
        p.rect_stroke(
            box_rect,
            CornerRadius::same(2),
            Stroke::new(1.2, col),
            StrokeKind::Middle,
        );
        match kind {
            DockToggleKind::LeftSidebar => {
                let split_x = box_rect.left() + 4.8;
                if active {
                    p.rect_filled(
                        Rect::from_min_max(box_rect.min, pos2(split_x, box_rect.max.y)),
                        CornerRadius::same(1),
                        to_color(palette.accent),
                    );
                } else {
                    p.line_segment(
                        [pos2(split_x, box_rect.top()), pos2(split_x, box_rect.bottom())],
                        Stroke::new(1.1, col),
                    );
                }
            }
            DockToggleKind::BottomPanel => {
                let split_y = box_rect.bottom() - 4.2;
                if active {
                    p.rect_filled(
                        Rect::from_min_max(pos2(box_rect.min.x, split_y), box_rect.max),
                        CornerRadius::same(1),
                        to_color(palette.accent),
                    );
                } else {
                    p.line_segment(
                        [pos2(box_rect.left(), split_y), pos2(box_rect.right(), split_y)],
                        Stroke::new(1.1, col),
                    );
                }
            }
            DockToggleKind::RightAi => {
                let split_x = box_rect.right() - 4.8;
                if active {
                    p.rect_filled(
                        Rect::from_min_max(pos2(split_x, box_rect.min.y), box_rect.max),
                        CornerRadius::same(1),
                        to_color(palette.accent),
                    );
                } else {
                    p.line_segment(
                        [pos2(split_x, box_rect.top()), pos2(split_x, box_rect.bottom())],
                        Stroke::new(1.1, col),
                    );
                }
            }
        }
    }
    resp.on_hover_text(tooltip)
}

/// Strips Windows extended-length path prefix (`\\?\`) for clean UI display.
pub fn display_clean_path(raw: &str) -> String {
    raw.strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix("//?/"))
        .unwrap_or(raw)
        .to_owned()
}

/// Loads crisp native OS UI & monospace fonts once at startup (0% idle CPU).
pub fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let ui_candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/HelveticaNeue.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    };

    let semibold_candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/HelveticaNeue.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        ]
    };

    let mono_candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\CascadiaCode.ttf",
            r"C:\Windows\Fonts\CascadiaMono.ttf",
            r"C:\Windows\Fonts\consola.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Menlo.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
            "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        ]
    };

    if let Some(bytes) = load_first_existing_font(ui_candidates) {
        fonts
            .font_data
            .insert("cj_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "cj_ui".to_owned());
        }
    }

    let mut semibold_stack = vec!["cj_ui".to_owned()];
    if let Some(bytes) = load_first_existing_font(semibold_candidates) {
        fonts.font_data.insert(
            "cj_ui_semibold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        semibold_stack.insert(0, "cj_ui_semibold".to_owned());
    }
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        for fallback in prop {
            if !semibold_stack.contains(fallback) {
                semibold_stack.push(fallback.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_stack);

    if let Some(bytes) = load_first_existing_font(mono_candidates) {
        fonts
            .font_data
            .insert("cj_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "cj_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn load_first_existing_font(paths: &[&str]) -> Option<Vec<u8>> {
    for p in paths {
        let path = Path::new(p);
        if path.is_file()
            && let Ok(bytes) = fs::read(path)
            && !bytes.is_empty()
        {
            return Some(bytes);
        }
    }
    None
}

/// Applies the `CreatingJ` IDE Design System (`IntelliJ` Islands Dark × Zed One Dark × Cursor).
#[allow(clippy::too_many_lines)]
pub fn apply_ide_theme(ctx: &egui::Context, theme: ThemeKind) {
    let p = theme.palette();
    let is_dark = theme.is_dark();
    let egui_theme = if is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };

    let mut style = (*ctx.style_of(egui_theme)).clone();
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(12.5, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(16.0, FontFamily::Proportional),
    );

    style.spacing.item_spacing = vec2(6.0, 5.0);
    style.spacing.button_padding = vec2(9.0, 4.0);
    style.spacing.interact_size.y = 24.0;
    style.spacing.indent = 16.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();

    let mut visuals = if is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    let bg_app = to_color(p.bg_app);
    let bg_panel = to_color(p.bg_panel);
    let bg_editor = to_color(p.bg_editor);
    let bg_elevated = to_color(p.bg_elevated);
    let border = to_color(p.border);
    let text_primary = to_color(p.text_primary);
    let text_muted = to_color(p.text_muted);
    let accent = to_color(p.accent);

    let hover_bg = if is_dark {
        Color32::from_rgb(35, 39, 50)
    } else {
        Color32::from_rgb(228, 231, 240)
    };
    let active_bg = if is_dark {
        Color32::from_rgb(44, 49, 63)
    } else {
        Color32::from_rgb(216, 220, 232)
    };
    let subtle_border = if is_dark {
        Color32::from_rgb(42, 46, 58)
    } else {
        border
    };

    visuals.panel_fill = bg_panel;
    visuals.window_fill = bg_panel;
    visuals.extreme_bg_color = bg_app;
    visuals.faint_bg_color = bg_app;
    visuals.code_bg_color = bg_editor;
    visuals.override_text_color = Some(text_primary);
    visuals.hyperlink_color = accent;

    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0, subtle_border);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(if is_dark { 150 } else { 36 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if is_dark { 125 } else { 28 }),
    };

    // Noninteractive: hairline separators and clean muted labels
    visuals.widgets.noninteractive.bg_fill = bg_panel;
    visuals.widgets.noninteractive.weak_bg_fill = bg_panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, text_muted);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    // Inactive: calm matte surface without noisy heavy borders
    visuals.widgets.inactive.bg_fill = bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    // Hovered: refined tonal lift
    visuals.widgets.hovered.bg_fill = hover_bg;
    visuals.widgets.hovered.weak_bg_fill = bg_elevated;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, subtle_border);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    // Active / pressed
    visuals.widgets.active.bg_fill = active_bg;
    visuals.widgets.active.weak_bg_fill = active_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.expansion = 0.0;

    // Open combo/popup
    visuals.widgets.open.bg_fill = hover_bg;
    visuals.widgets.open.weak_bg_fill = hover_bg;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    // Clean cobalt selection wash
    visuals.selection.bg_fill = accent.linear_multiply(if is_dark { 0.24 } else { 0.14 });
    visuals.selection.stroke = Stroke::new(1.0, accent);

    visuals.text_cursor.stroke = Stroke::new(1.5, accent);
    visuals.striped = false;

    style.visuals = visuals;
    ctx.set_style_of(egui_theme, style);
    ctx.set_theme(egui_theme);
}

/// Floating elevated modal frame (Zed / Linear Command Palette style).
pub fn ds_modal_frame(palette: ThemePalette) -> Frame {
    Frame::new()
        .fill(to_color(palette.bg_panel))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .shadow(Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(120),
        })
}

/// Solid primary CTA button (Linear × Cursor crisp style).
pub fn ds_primary_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    full_width: bool,
    palette: ThemePalette,
) -> Response {
    let font = ds_semibold_font(12.0);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE));
    let w = if full_width {
        ui.available_width().max(80.0)
    } else {
        (galley.size().x + 24.0).max(74.0)
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 29.0), sense);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let accent = to_color(palette.accent);
        let bg = if !enabled {
            to_color(palette.bg_elevated)
        } else if resp.is_pointer_button_down_on() {
            accent.linear_multiply(0.84)
        } else if resp.hovered() {
            accent
        } else {
            accent.linear_multiply(0.92)
        };
        let fg = if enabled {
            Color32::WHITE
        } else {
            to_color(palette.text_muted)
        };
        p.rect_filled(rect, CornerRadius::same(6), bg);
        if !enabled {
            p.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, to_color(palette.border)),
                StrokeKind::Inside,
            );
        }
        p.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    }
    resp
}

/// Subtle secondary button with calm matte surface and hairline border.
pub fn ds_secondary_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    palette: ThemePalette,
) -> Response {
    let font = FontId::new(11.8, FontFamily::Proportional);
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), to_color(palette.text_primary))
    });
    let w = (galley.size().x + 18.0).max(58.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), sense);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if resp.hovered() && enabled {
            to_color(palette.bg_elevated)
        } else {
            to_color(palette.bg_panel)
        };
        let fg = if enabled {
            to_color(palette.text_primary)
        } else {
            to_color(palette.text_muted)
        };
        p.rect_filled(rect, CornerRadius::same(6), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, to_color(palette.border)),
            StrokeKind::Inside,
        );
        p.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    }
    resp
}

/// Top-bar project switcher with semibold title and custom vector chevron.
pub fn ds_project_switcher(ui: &mut egui::Ui, label: &str, palette: ThemePalette) -> Response {
    let font = ds_semibold_font(12.5);
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), to_color(palette.text_primary))
    });
    let w = (galley.size().x + 28.0).clamp(90.0, 230.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(6), to_color(palette.bg_elevated));
        }
        p.text(
            pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            to_color(palette.text_primary),
        );
        let cx = rect.right() - 10.0;
        let cy = rect.center().y + 0.5;
        let s = Stroke::new(1.3, to_color(palette.text_muted));
        p.line_segment([pos2(cx - 3.5, cy - 1.8), pos2(cx, cy + 1.8)], s);
        p.line_segment([pos2(cx, cy + 1.8), pos2(cx + 3.5, cy - 1.8)], s);
    }
    resp
}

/// Top-bar Run ghost pill with crisp vector green Play triangle.
pub fn ds_run_pill_button(ui: &mut egui::Ui, palette: ThemePalette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(56.0, 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(6), to_color(palette.bg_elevated));
        }
        let green = to_color(palette.success);
        let tx = rect.left() + 12.0;
        let ty = rect.center().y;
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(tx - 3.0, ty - 4.0),
                pos2(tx + 4.0, ty),
                pos2(tx - 3.0, ty + 4.0),
            ],
            green,
            Stroke::NONE,
        ));
        p.text(
            pos2(rect.left() + 23.0, ty),
            Align2::LEFT_CENTER,
            "Run",
            ds_semibold_font(11.6),
            to_color(palette.text_primary),
        );
    }
    resp
}

/// Top-bar Debug ghost pill with crisp vector red indicator.
pub fn ds_debug_pill_button(ui: &mut egui::Ui, palette: ThemePalette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(66.0, 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(6), to_color(palette.bg_elevated));
        }
        let red = to_color(palette.danger);
        let cx = rect.left() + 12.0;
        let cy = rect.center().y;
        p.circle_filled(pos2(cx, cy), 3.4, red);
        p.circle_stroke(pos2(cx, cy), 5.2, Stroke::new(1.0, red.linear_multiply(0.45)));
        p.text(
            pos2(rect.left() + 23.0, cy),
            Align2::LEFT_CENTER,
            "Debug",
            ds_semibold_font(11.6),
            to_color(palette.text_primary),
        );
    }
    resp
}

/// Small 24x24 ghost vector icon button for panel headers (Refresh, +File, +Folder).
pub fn ds_small_icon_button(
    ui: &mut egui::Ui,
    icon: SmallIcon,
    tooltip: &str,
    palette: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(4), to_color(palette.bg_elevated));
        }
        let col = if resp.hovered() {
            to_color(palette.text_primary)
        } else {
            to_color(palette.text_muted)
        };
        let s = Stroke::new(1.3, col);
        let c = rect.center();
        match icon {
            SmallIcon::Refresh => {
                // Clean circular arrow made of 2 arcs + arrowhead
                p.circle_stroke(c, 4.8, s);
                // Break gap + arrowhead top-right
                p.rect_filled(
                    Rect::from_center_size(pos2(c.x + 4.5, c.y - 2.5), vec2(3.5, 3.5)),
                    CornerRadius::ZERO,
                    if resp.hovered() {
                        to_color(palette.bg_elevated)
                    } else {
                        to_color(palette.bg_panel)
                    },
                );
                p.line_segment([pos2(c.x + 2.0, c.y - 5.8), pos2(c.x + 5.2, c.y - 3.6)], s);
                p.line_segment([pos2(c.x + 5.2, c.y - 3.6), pos2(c.x + 2.5, c.y - 1.5)], s);
            }
            SmallIcon::NewFile => {
                let r = Rect::from_center_size(pos2(c.x - 1.0, c.y), vec2(9.0, 11.0));
                p.rect_stroke(r, CornerRadius::same(1), s, StrokeKind::Middle);
                p.line_segment([pos2(c.x + 3.5, c.y + 1.0), pos2(c.x + 3.5, c.y + 6.0)], s);
                p.line_segment([pos2(c.x + 1.0, c.y + 3.5), pos2(c.x + 6.0, c.y + 3.5)], s);
            }
            SmallIcon::NewFolder => {
                let r = Rect::from_min_max(pos2(c.x - 5.5, c.y - 2.5), pos2(c.x + 5.5, c.y + 4.5));
                p.rect_stroke(r, CornerRadius::same(1), s, StrokeKind::Middle);
                p.line_segment([pos2(c.x - 5.5, c.y - 2.5), pos2(c.x - 4.0, c.y - 4.5)], s);
                p.line_segment([pos2(c.x - 4.0, c.y - 4.5), pos2(c.x, c.y - 4.5)], s);
                p.line_segment([pos2(c.x, c.y - 0.5), pos2(c.x, c.y + 3.0)], s);
                p.line_segment([pos2(c.x - 1.8, c.y + 1.2), pos2(c.x + 1.8, c.y + 1.2)], s);
            }
        }
    }
    resp.on_hover_text(tooltip)
}

/// Crisp vector Explorer directory row with indent guides + chevron + folder icon.
pub fn ds_explorer_dir_row(
    ui: &mut egui::Ui,
    depth: usize,
    name: &str,
    expanded: bool,
    palette: ThemePalette,
) -> Response {
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(5), to_color(palette.bg_elevated));
        }
        // Subtle VS Code / IntelliJ tree indent guides
        let guide_stroke = Stroke::new(1.0, to_color(palette.border).linear_multiply(0.7));
        for level in 0..depth {
            #[allow(clippy::cast_precision_loss)]
            let gx = rect.left() + 9.0 + (level as f32) * 14.0;
            p.line_segment([pos2(gx, rect.top()), pos2(gx, rect.bottom())], guide_stroke);
        }
        #[allow(clippy::cast_precision_loss)]
        let base_x = rect.left() + 6.0 + (depth as f32) * 14.0;
        let cy = rect.center().y;
        let chev_stroke = Stroke::new(1.3, to_color(palette.text_muted));
        if expanded {
            p.line_segment([pos2(base_x, cy - 1.8), pos2(base_x + 3.2, cy + 1.8)], chev_stroke);
            p.line_segment([pos2(base_x + 3.2, cy + 1.8), pos2(base_x + 6.4, cy - 1.8)], chev_stroke);
        } else {
            p.line_segment([pos2(base_x + 1.5, cy - 3.2), pos2(base_x + 5.0, cy)], chev_stroke);
            p.line_segment([pos2(base_x + 5.0, cy), pos2(base_x + 1.5, cy + 3.2)], chev_stroke);
        }

        let fx = base_x + 12.0;
        let f_col = if expanded {
            to_color(palette.accent)
        } else {
            to_color(palette.text_muted)
        };
        let fs = Stroke::new(1.15, f_col);
        p.rect_stroke(
            Rect::from_min_max(pos2(fx, cy - 3.0), pos2(fx + 10.5, cy + 4.5)),
            CornerRadius::same(1),
            fs,
            StrokeKind::Middle,
        );
        p.line_segment([pos2(fx, cy - 3.0), pos2(fx + 1.5, cy - 4.8)], fs);
        p.line_segment([pos2(fx + 1.5, cy - 4.8), pos2(fx + 5.0, cy - 4.8)], fs);

        p.text(
            pos2(fx + 15.5, cy),
            Align2::LEFT_CENTER,
            name,
            FontId::new(12.2, FontFamily::Proportional),
            to_color(palette.text_primary),
        );
    }
    resp
}

/// Crisp Explorer file row with indent guides, active-file highlight, and language micro-badge.
pub fn ds_explorer_file_row(
    ui: &mut egui::Ui,
    depth: usize,
    badge: &str,
    badge_color: Color32,
    name: &str,
    selected: bool,
    palette: ThemePalette,
) -> Response {
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if selected {
            p.rect_filled(
                rect,
                CornerRadius::same(5),
                to_color(palette.accent).linear_multiply(0.22),
            );
        } else if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(5), to_color(palette.bg_elevated));
        }
        let guide_stroke = Stroke::new(1.0, to_color(palette.border).linear_multiply(0.7));
        for level in 0..depth {
            #[allow(clippy::cast_precision_loss)]
            let gx = rect.left() + 9.0 + (level as f32) * 14.0;
            p.line_segment([pos2(gx, rect.top()), pos2(gx, rect.bottom())], guide_stroke);
        }
        #[allow(clippy::cast_precision_loss)]
        let base_x = rect.left() + 18.0 + (depth as f32) * 14.0;
        let cy = rect.center().y;
        p.text(
            pos2(base_x, cy),
            Align2::LEFT_CENTER,
            badge,
            FontId::new(10.0, FontFamily::Monospace),
            badge_color,
        );
        p.text(
            pos2(base_x + 22.0, cy),
            Align2::LEFT_CENTER,
            name,
            FontId::new(12.2, FontFamily::Proportional),
            to_color(palette.text_primary),
        );
    }
    resp
}

/// Status bar colored dot painted natively (zero missing glyphs).
pub fn ds_status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().circle_filled(rect.center(), 3.4, color);
    }
}

/// Underlined panel sub-tab (Zed / Cursor crisp style with real Semibold active state).
pub fn ds_panel_tab(
    ui: &mut egui::Ui,
    active: bool,
    label: &str,
    palette: ThemePalette,
) -> Response {
    let font = if active {
        ds_semibold_font(11.8)
    } else {
        FontId::new(11.8, FontFamily::Proportional)
    };
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(
            label.to_owned(),
            font,
            if active {
                to_color(palette.text_primary)
            } else {
                to_color(palette.text_muted)
            },
        )
    });
    let desired = vec2(galley.size().x + 14.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() && !active {
            p.rect_filled(
                rect.shrink2(vec2(1.0, 3.0)),
                CornerRadius::same(5),
                to_color(palette.bg_elevated),
            );
        }
        let text_pos = pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5 - 1.0,
        );
        p.galley(text_pos, galley, Color32::WHITE);

        if active {
            let line_y = rect.bottom() - 1.0;
            p.line_segment(
                [pos2(rect.left() + 4.0, line_y), pos2(rect.right() - 4.0, line_y)],
                Stroke::new(2.0, to_color(palette.accent)),
            );
        }
    }
    resp
}

/// Authentic Zed / Cursor flush editor tab: active tab merges seamlessly with editor canvas + top accent line.
#[allow(clippy::too_many_arguments)]
pub fn ds_editor_tab(
    ui: &mut egui::Ui,
    title: &str,
    badge: &str,
    badge_color: Color32,
    dirty: bool,
    active: bool,
    secondary: bool,
    palette: ThemePalette,
) -> (bool, bool) {
    let title_font = if active {
        ds_semibold_font(12.0)
    } else {
        FontId::new(12.0, FontFamily::Proportional)
    };
    let badge_font = FontId::new(9.8, FontFamily::Monospace);

    let title_color = if active {
        to_color(palette.text_primary)
    } else {
        to_color(palette.text_muted)
    };
    let title_galley = ui.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), title_font, title_color));
    let badge_galley = ui.fonts_mut(|f| f.layout_no_wrap(badge.to_owned(), badge_font, badge_color));

    let width =
        (12.0 + badge_galley.size().x + 7.0 + title_galley.size().x + 28.0).clamp(96.0, 240.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());

    let close_rect =
        Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(16.0, 16.0));
    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
    let close_hovered = pointer_pos.is_some_and(|p| close_rect.contains(p));
    let mut clicked = false;
    let mut closed = false;

    if resp.middle_clicked() {
        closed = true;
    } else if resp.clicked() {
        if close_hovered {
            closed = true;
        } else {
            clicked = true;
        }
    }

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if active {
            p.rect_filled(rect, CornerRadius::ZERO, to_color(palette.bg_editor));
            p.line_segment(
                [pos2(rect.left(), rect.top() + 1.0), pos2(rect.right(), rect.top() + 1.0)],
                Stroke::new(2.0, to_color(palette.accent)),
            );
        } else if secondary {
            p.rect_filled(rect, CornerRadius::ZERO, to_color(palette.bg_editor).linear_multiply(0.92));
            p.line_segment(
                [pos2(rect.left(), rect.top() + 1.0), pos2(rect.right(), rect.top() + 1.0)],
                Stroke::new(2.0, to_color(palette.accent_secondary)),
            );
        } else if resp.hovered() {
            p.rect_filled(rect, CornerRadius::ZERO, to_color(palette.bg_elevated));
        }

        // Subtle right divider hairline between tabs
        p.line_segment(
            [pos2(rect.right() - 0.5, rect.top() + 6.0), pos2(rect.right() - 0.5, rect.bottom() - 6.0)],
            Stroke::new(1.0, to_color(palette.border)),
        );
        if !active {
            p.line_segment(
                [pos2(rect.left(), rect.bottom() - 0.5), pos2(rect.right(), rect.bottom() - 0.5)],
                Stroke::new(1.0, to_color(palette.border)),
            );
        }

        let bx = rect.left() + 11.0;
        let by = rect.center().y - badge_galley.size().y * 0.5;
        let badge_w = badge_galley.size().x;
        p.galley(pos2(bx, by), badge_galley, Color32::WHITE);

        let tx = bx + badge_w + 7.0;
        let ty = rect.center().y - title_galley.size().y * 0.5;
        p.galley(pos2(tx, ty), title_galley, Color32::WHITE);

        if dirty && !resp.hovered() && !close_hovered {
            p.circle_filled(close_rect.center(), 3.2, to_color(palette.accent_secondary));
        } else if active || resp.hovered() || close_hovered {
            if close_hovered {
                p.rect_filled(close_rect, CornerRadius::same(4), to_color(palette.bg_elevated));
            }
            let x_col = if close_hovered {
                to_color(palette.text_primary)
            } else {
                to_color(palette.text_muted)
            };
            let c = close_rect.center();
            let r = 3.4;
            p.line_segment(
                [pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)],
                Stroke::new(1.2, x_col),
            );
            p.line_segment(
                [pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)],
                Stroke::new(1.2, x_col),
            );
        }
    }

    (clicked, closed)
}

/// Centered top command/search trigger pill (Cursor / VS Code / Zed style).
pub fn ds_command_pill(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    width: f32,
    palette: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width.clamp(150.0, 340.0), 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if resp.hovered() {
            to_color(palette.bg_elevated)
        } else {
            to_color(palette.bg_panel)
        };
        let border = if resp.hovered() {
            to_color(palette.accent).linear_multiply(0.6)
        } else {
            to_color(palette.border)
        };
        p.rect_filled(rect, CornerRadius::same(6), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let icon_center = pos2(rect.left() + 13.0, rect.center().y - 0.5);
        let icon_col = to_color(palette.text_muted);
        p.circle_stroke(icon_center, 4.0, Stroke::new(1.2, icon_col));
        p.line_segment(
            [
                pos2(icon_center.x + 2.8, icon_center.y + 2.8),
                pos2(icon_center.x + 5.6, icon_center.y + 5.6),
            ],
            Stroke::new(1.3, icon_col),
        );

        p.text(
            pos2(rect.left() + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::new(11.5, FontFamily::Proportional),
            to_color(palette.text_muted),
        );

        p.text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::new(10.5, FontFamily::Monospace),
            to_color(palette.text_muted).linear_multiply(0.8),
        );
    }
    resp
}

/// Clean keyboard shortcut chip (`Ctrl+P`).
pub fn ds_kbd_chip(ui: &mut egui::Ui, text: &str, palette: ThemePalette) {
    if text.is_empty() {
        return;
    }
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .stroke(Stroke::new(0.5, to_color(palette.border)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::new(10.5, FontFamily::Monospace))
                    .color(to_color(palette.text_muted)),
            );
        });
}

/// Activity Rail button with custom vector icon & `IntelliJ`/VS Code active indicator.
pub fn ds_rail_button(
    ui: &mut egui::Ui,
    icon: RailIcon,
    active: bool,
    tooltip: &str,
    palette: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if active {
            p.rect_filled(
                rect.shrink(2.0),
                CornerRadius::same(6),
                to_color(palette.bg_elevated),
            );
            p.rect_filled(
                Rect::from_min_max(
                    pos2(rect.left() - 2.0, rect.top() + 7.0),
                    pos2(rect.left() + 0.5, rect.bottom() - 7.0),
                ),
                CornerRadius::same(2),
                to_color(palette.accent),
            );
        } else if resp.hovered() {
            p.rect_filled(
                rect.shrink(2.0),
                CornerRadius::same(6),
                to_color(palette.bg_elevated).linear_multiply(0.75),
            );
        }

        let fg = if active {
            to_color(palette.text_primary)
        } else if resp.hovered() {
            to_color(palette.text_primary).linear_multiply(0.9)
        } else {
            to_color(palette.text_muted)
        };
        paint_rail_icon(p, rect.center(), icon, fg);
    }
    resp.on_hover_text(tooltip)
}

/// Crisp vector-drawn 16x16 IDE iconography (zero external icon fonts required).
#[allow(clippy::too_many_lines)]
pub fn paint_rail_icon(p: &egui::Painter, c: Pos2, icon: RailIcon, color: Color32) {
    let s = Stroke::new(1.35, color);
    match icon {
        RailIcon::Explorer => {
            let body = Rect::from_min_max(pos2(c.x - 7.0, c.y - 3.5), pos2(c.x + 7.0, c.y + 6.0));
            p.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x - 7.0, c.y - 3.5), pos2(c.x - 5.5, c.y - 6.0)], s);
            p.line_segment([pos2(c.x - 5.5, c.y - 6.0), pos2(c.x - 0.5, c.y - 6.0)], s);
            p.line_segment([pos2(c.x - 0.5, c.y - 6.0), pos2(c.x + 1.0, c.y - 3.5)], s);
        }
        RailIcon::Outline => {
            p.line_segment([pos2(c.x - 6.5, c.y - 5.0), pos2(c.x + 6.5, c.y - 5.0)], s);
            p.line_segment([pos2(c.x - 3.0, c.y - 1.5), pos2(c.x + 6.5, c.y - 1.5)], s);
            p.line_segment([pos2(c.x - 3.0, c.y + 2.0), pos2(c.x + 5.0, c.y + 2.0)], s);
            p.line_segment([pos2(c.x - 6.5, c.y + 5.5), pos2(c.x + 4.0, c.y + 5.5)], s);
            p.circle_filled(pos2(c.x - 5.5, c.y - 1.5), 1.2, color);
            p.circle_filled(pos2(c.x - 5.5, c.y + 2.0), 1.2, color);
        }
        RailIcon::Search => {
            p.circle_stroke(pos2(c.x - 1.5, c.y - 1.5), 5.0, s);
            p.line_segment(
                [pos2(c.x + 2.2, c.y + 2.2), pos2(c.x + 6.5, c.y + 6.5)],
                Stroke::new(1.6, color),
            );
        }
        RailIcon::Git => {
            let top_l = pos2(c.x - 4.0, c.y - 5.0);
            let bot_l = pos2(c.x - 4.0, c.y + 5.0);
            let top_r = pos2(c.x + 4.5, c.y - 2.5);
            p.line_segment([pos2(top_l.x, top_l.y + 2.2), pos2(bot_l.x, bot_l.y - 2.2)], s);
            p.line_segment([pos2(bot_l.x + 1.5, bot_l.y - 1.5), pos2(top_r.x, top_r.y + 2.2)], s);
            p.circle_stroke(top_l, 2.2, s);
            p.circle_stroke(bot_l, 2.2, s);
            p.circle_stroke(top_r, 2.2, s);
        }
        RailIcon::HttpClient => {
            // Crisp globe / API network icon
            p.circle_stroke(c, 6.2, s);
            p.line_segment([pos2(c.x - 6.0, c.y), pos2(c.x + 6.0, c.y)], s);
            p.line_segment([pos2(c.x, c.y - 6.0), pos2(c.x, c.y + 6.0)], s);
            p.line_segment([pos2(c.x - 4.4, c.y - 3.0), pos2(c.x + 4.4, c.y - 3.0)], s);
            p.line_segment([pos2(c.x - 4.4, c.y + 3.0), pos2(c.x + 4.4, c.y + 3.0)], s);
        }
        RailIcon::Database => {
            // Stacked database cylinder icon
            let top = Rect::from_center_size(pos2(c.x, c.y - 4.2), vec2(11.0, 3.8));
            p.rect_stroke(top, CornerRadius::same(2), s, StrokeKind::Inside);
            p.line_segment([pos2(c.x - 5.5, c.y - 2.3), pos2(c.x - 5.5, c.y + 5.2)], s);
            p.line_segment([pos2(c.x + 5.5, c.y - 2.3), pos2(c.x + 5.5, c.y + 5.2)], s);
            p.line_segment([pos2(c.x - 5.5, c.y + 1.4), pos2(c.x + 5.5, c.y + 1.4)], s);
            p.line_segment([pos2(c.x - 5.5, c.y + 5.2), pos2(c.x + 5.5, c.y + 5.2)], s);
        }
        RailIcon::DevSuite => {
            // 2x2 modular toolkit grid icon
            for (dx, dy) in [(-3.4, -3.4), (3.4, -3.4), (-3.4, 3.4), (3.4, 3.4)] {
                let r = Rect::from_center_size(pos2(c.x + dx, c.y + dy), vec2(5.0, 5.0));
                p.rect_stroke(r, CornerRadius::same(1), s, StrokeKind::Inside);
            }
        }
        RailIcon::Debug => {
            p.circle_stroke(c, 6.2, s);
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x - 2.0, c.y - 3.2),
                    pos2(c.x + 3.6, c.y),
                    pos2(c.x - 2.0, c.y + 3.2),
                ],
                color,
                Stroke::NONE,
            ));
        }
        RailIcon::Terminal => {
            let frame = Rect::from_center_size(c, vec2(14.0, 11.5));
            p.rect_stroke(frame, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x - 4.0, c.y - 2.5), pos2(c.x - 1.2, c.y)], s);
            p.line_segment([pos2(c.x - 1.2, c.y), pos2(c.x - 4.0, c.y + 2.5)], s);
            p.line_segment([pos2(c.x + 0.5, c.y + 2.5), pos2(c.x + 4.2, c.y + 2.5)], s);
        }
        RailIcon::Ai => {
            let pts = vec![
                pos2(c.x, c.y - 7.0),
                pos2(c.x + 2.1, c.y - 2.1),
                pos2(c.x + 7.0, c.y),
                pos2(c.x + 2.1, c.y + 2.1),
                pos2(c.x, c.y + 7.0),
                pos2(c.x - 2.1, c.y + 2.1),
                pos2(c.x - 7.0, c.y),
                pos2(c.x - 2.1, c.y - 2.1),
            ];
            p.add(egui::Shape::closed_line(pts, s));
        }
        RailIcon::Tasks => {
            p.line_segment([pos2(c.x + 1.0, c.y - 6.5), pos2(c.x - 4.0, c.y + 0.5)], s);
            p.line_segment([pos2(c.x - 4.0, c.y + 0.5), pos2(c.x + 0.5, c.y + 0.5)], s);
            p.line_segment([pos2(c.x + 0.5, c.y + 0.5), pos2(c.x - 1.5, c.y + 6.5)], s);
            p.line_segment([pos2(c.x - 1.5, c.y + 6.5), pos2(c.x + 4.5, c.y - 1.0)], s);
            p.line_segment([pos2(c.x + 4.5, c.y - 1.0), pos2(c.x + 0.2, c.y - 1.0)], s);
        }
        RailIcon::FolderOpen => {
            let body = Rect::from_min_max(pos2(c.x - 6.5, c.y - 3.0), pos2(c.x + 6.5, c.y + 5.5));
            p.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x, c.y - 0.5), pos2(c.x, c.y + 3.5)], s);
            p.line_segment([pos2(c.x - 2.0, c.y + 1.5), pos2(c.x + 2.0, c.y + 1.5)], s);
        }
        RailIcon::Settings => {
            p.circle_stroke(c, 5.2, s);
            p.circle_stroke(c, 2.0, s);
        }
    }
}

/// Welcome screen minimal action card (Cursor / Zed × Linear style).
pub fn ds_action_card(
    ui: &mut egui::Ui,
    icon: RailIcon,
    title: &str,
    subtitle: &str,
    shortcut: &str,
    width: f32,
    palette: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 68.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if resp.hovered() {
            to_color(palette.bg_elevated)
        } else {
            to_color(palette.bg_panel)
        };
        let border = if resp.hovered() {
            to_color(palette.accent).linear_multiply(0.75)
        } else {
            to_color(palette.border)
        };
        p.rect_filled(rect, CornerRadius::same(8), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let icon_tile = Rect::from_min_size(pos2(rect.left() + 12.0, rect.top() + 11.0), vec2(26.0, 26.0));
        p.rect_filled(
            icon_tile,
            CornerRadius::same(6),
            if resp.hovered() {
                to_color(palette.accent).linear_multiply(0.18)
            } else {
                to_color(palette.bg_app)
            },
        );
        paint_rail_icon(
            p,
            icon_tile.center(),
            icon,
            if resp.hovered() {
                to_color(palette.accent)
            } else {
                to_color(palette.text_primary)
            },
        );

        if !shortcut.is_empty() {
            p.text(
                pos2(rect.right() - 11.0, rect.top() + 20.0),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::new(10.0, FontFamily::Monospace),
                to_color(palette.text_muted),
            );
        }

        p.text(
            pos2(rect.left() + 12.0, rect.bottom() - 23.0),
            Align2::LEFT_CENTER,
            title,
            ds_semibold_font(12.2),
            to_color(palette.text_primary),
        );
        p.text(
            pos2(rect.left() + 12.0, rect.bottom() - 9.5),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::new(10.6, FontFamily::Proportional),
            to_color(palette.text_muted),
        );
    }
    resp
}
