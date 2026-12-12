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
    Debug,
    Terminal,
    Ai,
    Tasks,
    FolderOpen,
    Settings,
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

    let mono_candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\CascadiaMono.ttf",
            r"C:\Windows\Fonts\CascadiaCode.ttf",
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

/// Applies the `CreatingJ` IDE Design System (Zed One × `IntelliJ` New UI × Cursor).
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

    style.spacing.item_spacing = vec2(6.0, 4.0);
    style.spacing.button_padding = vec2(8.0, 3.5);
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
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 14)
    };
    let active_bg = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 22)
    };

    visuals.panel_fill = bg_panel;
    visuals.window_fill = bg_panel;
    visuals.extreme_bg_color = bg_editor;
    visuals.faint_bg_color = bg_app;
    visuals.code_bg_color = bg_editor;
    visuals.override_text_color = Some(text_primary);
    visuals.hyperlink_color = accent;

    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0, border);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if is_dark { 115 } else { 36 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if is_dark { 90 } else { 28 }),
    };

    // Noninteractive: zero ugly boxes around text/separators
    visuals.widgets.noninteractive.bg_fill = bg_panel;
    visuals.widgets.noninteractive.weak_bg_fill = bg_panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, text_muted);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    // Inactive: Zed-style ghost / subtle surface buttons, no harsh stroke
    visuals.widgets.inactive.bg_fill = bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    // Hovered: clean surface lift without loud glowing border
    visuals.widgets.hovered.bg_fill = bg_elevated;
    visuals.widgets.hovered.weak_bg_fill = hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(0.5, border);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
    visuals.widgets.hovered.expansion = 0.0;

    // Active / pressed
    visuals.widgets.active.bg_fill = bg_elevated;
    visuals.widgets.active.weak_bg_fill = active_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);
    visuals.widgets.active.expansion = 0.0;

    // Open combo/popup
    visuals.widgets.open.bg_fill = bg_elevated;
    visuals.widgets.open.weak_bg_fill = bg_elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(5);

    // Clean cobalt selection wash
    visuals.selection.bg_fill = accent.linear_multiply(if is_dark { 0.24 } else { 0.16 });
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

/// Underlined panel sub-tab (Zed / `IntelliJ` New UI style).
pub fn ds_panel_tab(
    ui: &mut egui::Ui,
    active: bool,
    label: &str,
    palette: ThemePalette,
) -> Response {
    let font = FontId::new(11.8, FontFamily::Proportional);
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
    let desired = vec2(galley.size().x + 14.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() && !active {
            p.rect_filled(
                rect.shrink2(vec2(1.0, 2.0)),
                CornerRadius::same(4),
                to_color(palette.bg_elevated).linear_multiply(0.65),
            );
        }
        let text_pos = pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5 - 1.0,
        );
        p.galley(text_pos, galley, Color32::WHITE);

        if active {
            let line_y = rect.bottom() - 1.5;
            p.line_segment(
                [pos2(rect.left() + 5.0, line_y), pos2(rect.right() - 5.0, line_y)],
                Stroke::new(2.0, to_color(palette.accent)),
            );
        }
    }
    resp
}

/// Zed / `IntelliJ` flush editor tab with top accent line and inline close button.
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
    let title_font = FontId::new(12.0, FontFamily::Proportional);
    let badge_font = FontId::new(10.0, FontFamily::Monospace);

    let title_color = if active {
        to_color(palette.text_primary)
    } else {
        to_color(palette.text_muted)
    };
    let title_galley = ui.fonts_mut(|f| f.layout_no_wrap(title.to_owned(), title_font, title_color));
    let badge_galley = ui.fonts_mut(|f| f.layout_no_wrap(badge.to_owned(), badge_font, badge_color));

    let width = (12.0 + badge_galley.size().x + 7.0 + title_galley.size().x + 28.0).clamp(92.0, 240.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());

    let close_rect = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(16.0, 16.0));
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
        let bg = if active {
            to_color(palette.bg_editor)
        } else if resp.hovered() {
            to_color(palette.bg_panel)
        } else {
            to_color(palette.bg_app)
        };
        p.rect_filled(rect, CornerRadius::ZERO, bg);

        // Right hairline divider between tabs
        p.line_segment(
            [pos2(rect.right(), rect.top() + 5.0), pos2(rect.right(), rect.bottom() - 5.0)],
            Stroke::new(1.0, to_color(palette.border)),
        );

        // Active top indicator (VS Code / Zed / IntelliJ style)
        if active {
            p.line_segment(
                [pos2(rect.left(), rect.top() + 1.0), pos2(rect.right(), rect.top() + 1.0)],
                Stroke::new(2.0, to_color(palette.accent)),
            );
        } else if secondary {
            p.line_segment(
                [pos2(rect.left(), rect.top() + 1.0), pos2(rect.right(), rect.top() + 1.0)],
                Stroke::new(2.0, to_color(palette.accent_secondary)),
            );
        }

        // Language micro-badge
        let bx = rect.left() + 10.0;
        let by = rect.center().y - badge_galley.size().y * 0.5;
        let badge_w = badge_galley.size().x;
        p.galley(pos2(bx, by), badge_galley, Color32::WHITE);

        // Title
        let tx = bx + badge_w + 7.0;
        let ty = rect.center().y - title_galley.size().y * 0.5;
        p.galley(pos2(tx, ty), title_galley, Color32::WHITE);

        // Dirty dot or Close ×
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
            let r = 3.5;
            p.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], Stroke::new(1.2, x_col));
            p.line_segment([pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)], Stroke::new(1.2, x_col));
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
    let (rect, resp) = ui.allocate_exact_size(vec2(width.clamp(160.0, 360.0), 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if resp.hovered() {
            to_color(palette.bg_elevated)
        } else {
            to_color(palette.bg_panel)
        };
        let border = if resp.hovered() {
            to_color(palette.accent).linear_multiply(0.55)
        } else {
            to_color(palette.border)
        };
        p.rect_filled(rect, CornerRadius::same(6), bg);
        p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, border), StrokeKind::Inside);

        // Mini search loupe icon
        let icon_center = pos2(rect.left() + 13.0, rect.center().y - 0.5);
        let icon_col = to_color(palette.text_muted);
        p.circle_stroke(icon_center, 4.0, Stroke::new(1.2, icon_col));
        p.line_segment(
            [pos2(icon_center.x + 2.8, icon_center.y + 2.8), pos2(icon_center.x + 5.6, icon_center.y + 5.6)],
            Stroke::new(1.3, icon_col),
        );

        p.text(
            pos2(rect.left() + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::new(11.5, FontFamily::Proportional),
            to_color(palette.text_muted),
        );

        // Right-aligned kbd hint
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
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if active {
            p.rect_filled(
                rect.shrink(2.0),
                CornerRadius::same(6),
                to_color(palette.bg_elevated),
            );
            // Crisp left active accent pill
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
                to_color(palette.bg_elevated).linear_multiply(0.65),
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
            // Folder outline
            let body = Rect::from_min_max(pos2(c.x - 7.0, c.y - 3.5), pos2(c.x + 7.0, c.y + 6.0));
            p.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x - 7.0, c.y - 3.5), pos2(c.x - 5.5, c.y - 6.0)], s);
            p.line_segment([pos2(c.x - 5.5, c.y - 6.0), pos2(c.x - 0.5, c.y - 6.0)], s);
            p.line_segment([pos2(c.x - 0.5, c.y - 6.0), pos2(c.x + 1.0, c.y - 3.5)], s);
        }
        RailIcon::Outline => {
            // Structured symbol bars
            p.line_segment([pos2(c.x - 6.5, c.y - 5.0), pos2(c.x + 6.5, c.y - 5.0)], s);
            p.line_segment([pos2(c.x - 3.0, c.y - 1.5), pos2(c.x + 6.5, c.y - 1.5)], s);
            p.line_segment([pos2(c.x - 3.0, c.y + 2.0), pos2(c.x + 5.0, c.y + 2.0)], s);
            p.line_segment([pos2(c.x - 6.5, c.y + 5.5), pos2(c.x + 4.0, c.y + 5.5)], s);
            p.circle_filled(pos2(c.x - 5.5, c.y - 1.5), 1.2, color);
            p.circle_filled(pos2(c.x - 5.5, c.y + 2.0), 1.2, color);
        }
        RailIcon::Search => {
            p.circle_stroke(pos2(c.x - 1.5, c.y - 1.5), 5.0, s);
            p.line_segment([pos2(c.x + 2.2, c.y + 2.2), pos2(c.x + 6.5, c.y + 6.5)], Stroke::new(1.6, color));
        }
        RailIcon::Git => {
            // Git branch graph: 3 nodes + fork
            let top_l = pos2(c.x - 4.0, c.y - 5.0);
            let bot_l = pos2(c.x - 4.0, c.y + 5.0);
            let top_r = pos2(c.x + 4.5, c.y - 2.5);
            p.line_segment([pos2(top_l.x, top_l.y + 2.2), pos2(bot_l.x, bot_l.y - 2.2)], s);
            p.line_segment([pos2(bot_l.x + 1.5, bot_l.y - 1.5), pos2(top_r.x, top_r.y + 2.2)], s);
            p.circle_stroke(top_l, 2.2, s);
            p.circle_stroke(bot_l, 2.2, s);
            p.circle_stroke(top_r, 2.2, s);
        }
        RailIcon::Debug => {
            // Clean play + bug/breakpoint ring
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
            // Rounded terminal box with >_
            let frame = Rect::from_center_size(c, vec2(14.0, 11.5));
            p.rect_stroke(frame, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment([pos2(c.x - 4.0, c.y - 2.5), pos2(c.x - 1.2, c.y)], s);
            p.line_segment([pos2(c.x - 1.2, c.y), pos2(c.x - 4.0, c.y + 2.5)], s);
            p.line_segment([pos2(c.x + 0.5, c.y + 2.5), pos2(c.x + 4.2, c.y + 2.5)], s);
        }
        RailIcon::Ai => {
            // 4-point crisp AI sparkle diamond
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
            // Bolt / run checklist
            p.line_segment([pos2(c.x + 1.0, c.y - 6.5), pos2(c.x - 4.0, c.y + 0.5)], s);
            p.line_segment([pos2(c.x - 4.0, c.y + 0.5), pos2(c.x + 0.5, c.y + 0.5)], s);
            p.line_segment([pos2(c.x + 0.5, c.y + 0.5), pos2(c.x - 1.5, c.y + 6.5)], s);
            p.line_segment([pos2(c.x - 1.5, c.y + 6.5), pos2(c.x + 4.5, c.y - 1.0)], s);
            p.line_segment([pos2(c.x + 4.5, c.y - 1.0), pos2(c.x + 0.2, c.y - 1.0)], s);
        }
        RailIcon::FolderOpen => {
            // Folder + small '+' badge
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

/// Welcome screen minimal action card (Cursor / Zed style).
pub fn ds_action_card(
    ui: &mut egui::Ui,
    icon: RailIcon,
    title: &str,
    subtitle: &str,
    shortcut: &str,
    width: f32,
    palette: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 62.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if resp.hovered() {
            to_color(palette.bg_elevated)
        } else {
            to_color(palette.bg_panel)
        };
        let border = if resp.hovered() {
            to_color(palette.accent).linear_multiply(0.65)
        } else {
            to_color(palette.border)
        };
        p.rect_filled(rect, CornerRadius::same(8), bg);
        p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, border), StrokeKind::Inside);

        paint_rail_icon(
            p,
            pos2(rect.left() + 20.0, rect.top() + 20.0),
            icon,
            if resp.hovered() {
                to_color(palette.accent)
            } else {
                to_color(palette.text_primary)
            },
        );

        if !shortcut.is_empty() {
            p.text(
                pos2(rect.right() - 10.0, rect.top() + 18.0),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::new(10.0, FontFamily::Monospace),
                to_color(palette.text_muted),
            );
        }

        p.text(
            pos2(rect.left() + 12.0, rect.bottom() - 24.0),
            Align2::LEFT_CENTER,
            title,
            FontId::new(12.5, FontFamily::Proportional),
            to_color(palette.text_primary),
        );
        p.text(
            pos2(rect.left() + 12.0, rect.bottom() - 10.0),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::new(10.8, FontFamily::Proportional),
            to_color(palette.text_muted),
        );
    }
    resp
}
