use crate::to_color;
use creatingj_search::{SearchOptions, SearchReport, quick_find_files, search_workspace};
use creatingj_settings::ThemePalette;
use creatingj_syntax::LanguageId;
use creatingj_workspace::LazyFileTree;
use eframe::egui::{self, RichText, ScrollArea, TextEdit};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

pub enum SidebarAction {
    OpenWorkspace(PathBuf),
    OpenFile {
        path: PathBuf,
        line: Option<usize>,
        col: Option<usize>,
    },
    Notice(String),
}

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    pub report: Option<SearchReport>,
    pub running: bool,
    pending_rx: Option<Receiver<SearchReport>>,
}

impl SearchState {
    pub fn poll_results(&mut self) {
        if let Some(rx) = &self.pending_rx
            && let Ok(report) = rx.try_recv()
        {
            self.report = Some(report);
            self.running = false;
            self.pending_rx = None;
        }
    }

    pub fn trigger(&mut self, root: PathBuf, ctx: egui::Context) {
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            self.report = None;
            self.running = false;
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending_rx = Some(rx);
        self.running = true;

        std::thread::spawn(move || {
            let report = search_workspace(&root, &query, &SearchOptions::default());
            let _ = tx.send(report);
            ctx.request_repaint();
        });
    }
}

#[allow(clippy::too_many_lines)]
pub fn render_explorer_tab(
    ui: &mut egui::Ui,
    workspace_input: &mut String,
    file_filter: &mut String,
    tree: &mut Option<LazyFileTree>,
    palette: ThemePalette,
) -> Option<SidebarAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(workspace_input)
                .desired_width(140.0)
                .hint_text("Caminho da pasta..."),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Abrir").clicked() || enter {
            let path = PathBuf::from(workspace_input.trim());
            if !path.as_os_str().is_empty() {
                action = Some(SidebarAction::OpenWorkspace(path));
            }
        }
    });

    if let Some(ws) = tree.as_mut() {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(file_filter)
                    .desired_width(140.0)
                    .hint_text("Filtrar arquivo..."),
            );
            if ui.small_button("Atualizar").clicked()
                && let Err(err) = ws.refresh()
            {
                action = Some(SidebarAction::Notice(format!(
                    "Erro ao atualizar árvore: {err}"
                )));
            }
        });
        ui.separator();

        let filter = file_filter.trim();
        if filter.is_empty() {
            let entries = ws.visible_entries();
            let mut toggle_dir: Option<PathBuf> = None;

            ScrollArea::vertical()
                .id_salt("creatingj_lazy_tree")
                .show(ui, |ui| {
                    for entry in entries {
                        let indent = "  ".repeat(entry.depth);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if entry.is_dir {
                                let marker = if entry.expanded { "▾" } else { "▸" };
                                let label = format!("{indent}{marker} {}", entry.name);
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(label)
                                            .small()
                                            .strong()
                                            .color(to_color(palette.text_primary)),
                                    )
                                    .clicked()
                                {
                                    toggle_dir = Some(entry.relative_path);
                                }
                            } else {
                                let lang = LanguageId::from_path(Some(&entry.full_path));
                                ui.label(
                                    RichText::new(format!("{indent} {}", lang.short_badge()))
                                        .monospace()
                                        .small()
                                        .color(to_color(lang.badge_color())),
                                );
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(&entry.name)
                                            .small()
                                            .color(to_color(palette.text_primary)),
                                    )
                                    .clicked()
                                {
                                    action = Some(SidebarAction::OpenFile {
                                        path: entry.full_path,
                                        line: None,
                                        col: None,
                                    });
                                }
                            }
                        });
                    }
                });

            if let Some(rel) = toggle_dir
                && let Err(err) = ws.toggle_dir(&rel)
            {
                action = Some(SidebarAction::Notice(format!("Erro ao abrir pasta: {err}")));
            }
        } else {
            let root = ws.root().to_path_buf();
            let hits = quick_find_files(&root, filter, 60);
            ScrollArea::vertical()
                .id_salt("creatingj_quick_files")
                .show(ui, |ui| {
                    if hits.is_empty() {
                        ui.label(
                            RichText::new("Nenhum arquivo correspondente.")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                    for rel in hits {
                        let label = rel.to_string_lossy().replace('\\', "/");
                        if ui.selectable_label(false, label).clicked() {
                            action = Some(SidebarAction::OpenFile {
                                path: root.join(rel),
                                line: None,
                                col: None,
                            });
                        }
                    }
                });
        }
    } else {
        ui.add_space(6.0);
        ui.label(
            RichText::new("Informe uma pasta acima ou passe o caminho pela linha de comando.")
                .small()
                .color(to_color(palette.text_muted)),
        );
    }

    action
}

pub fn render_search_tab(
    ui: &mut egui::Ui,
    search: &mut SearchState,
    tree: Option<&LazyFileTree>,
    palette: ThemePalette,
) -> Option<SidebarAction> {
    let mut action = None;

    let Some(ws) = tree else {
        ui.label(
            RichText::new("Abra um workspace para buscar nos arquivos.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return None;
    };

    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(&mut search.query)
                .desired_width(140.0)
                .hint_text("Buscar texto..."),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button("Buscar").clicked() || enter) && !search.running {
            search.trigger(ws.root().to_path_buf(), ui.ctx().clone());
        }
    });

    if search.running {
        ui.label(
            RichText::new("Buscando em segundo plano...")
                .small()
                .color(to_color(palette.accent)),
        );
    } else if let Some(report) = &search.report {
        let suffix = if report.truncated {
            " (limite atingido)"
        } else {
            ""
        };
        ui.label(
            RichText::new(format!(
                "{} ocorrência(s) em {} arquivo(s){suffix}",
                report.matches.len(),
                report.files_scanned
            ))
            .small()
            .color(to_color(palette.text_muted)),
        );
        ui.separator();

        ScrollArea::vertical()
            .id_salt("creatingj_search_results")
            .show(ui, |ui| {
                for m in &report.matches {
                    let rel = m.relative_path.to_string_lossy().replace('\\', "/");
                    let title = format!("{rel}:{}", m.line_number);
                    if ui.selectable_label(false, title).clicked() {
                        action = Some(SidebarAction::OpenFile {
                            path: m.full_path.clone(),
                            line: Some(m.line_number.saturating_sub(1)),
                            col: Some(m.column),
                        });
                    }
                    ui.label(
                        RichText::new(&m.preview)
                            .small()
                            .monospace()
                            .color(to_color(palette.text_muted)),
                    );
                    ui.add_space(4.0);
                }
            });
    }

    action
}
