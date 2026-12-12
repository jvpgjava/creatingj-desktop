use crate::to_color;
use creatingj_search::{
    SearchOptions, SearchReport, quick_find_files, replace_in_workspace, search_workspace,
};
use creatingj_settings::ThemePalette;
use creatingj_syntax::LanguageId;
use creatingj_workspace::{LazyFileTree, safe_resolve};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

pub enum SidebarAction {
    PickFolder,
    PickFile,
    OpenWorkspace(PathBuf),
    OpenFile {
        path: PathBuf,
        line: Option<usize>,
        col: Option<usize>,
    },
    Notice(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplorerPrompt {
    NewFile,
    NewFolder,
    Rename { target: PathBuf, original_name: String },
    ConfirmDelete { target: PathBuf, display: String },
}

#[derive(Default)]
pub struct ExplorerCrudState {
    pub prompt: Option<ExplorerPrompt>,
    pub input: String,
}

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    pub replace_with: String,
    pub case_sensitive: bool,
    pub show_replace: bool,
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
            let report = search_workspace(
                &root,
                &query,
                &SearchOptions {
                    case_sensitive: false,
                    ..SearchOptions::default()
                },
            );
            let _ = tx.send(report);
            ctx.request_repaint();
        });
    }
}

#[allow(clippy::too_many_lines)]
pub fn render_explorer_tab(
    ui: &mut egui::Ui,
    file_filter: &mut String,
    crud: &mut ExplorerCrudState,
    tree: &mut Option<LazyFileTree>,
    recent_workspaces: &[String],
    palette: ThemePalette,
) -> Option<SidebarAction> {
    let mut action = None;

    ui.horizontal_wrapped(|ui| {
        if ui
            .button(
                RichText::new("Abrir Pasta...")
                    .small()
                    .strong()
                    .color(to_color(palette.accent)),
            )
            .clicked()
        {
            action = Some(SidebarAction::PickFolder);
        }
        if ui.small_button("Arquivo...").clicked() {
            action = Some(SidebarAction::PickFile);
        }
        if tree.is_some() {
            if ui.small_button("+Arq").on_hover_text("Criar novo arquivo no workspace").clicked() {
                crud.prompt = Some(ExplorerPrompt::NewFile);
                crud.input.clear();
            }
            if ui.small_button("+Dir").on_hover_text("Criar nova pasta no workspace").clicked() {
                crud.prompt = Some(ExplorerPrompt::NewFolder);
                crud.input.clear();
            }
        }
        if let Some(ws) = tree.as_mut()
            && ui.small_button("↻").on_hover_text("Atualizar árvore").clicked()
            && let Err(err) = ws.refresh()
        {
            action = Some(SidebarAction::Notice(format!(
                "Erro ao atualizar árvore: {err}"
            )));
        }
    });

    if let Some(ws) = tree.as_mut() {
        if let Some(crud_action) = render_crud_prompt(ui, crud, ws, palette) {
            action = Some(crud_action);
        }

        ui.add_space(4.0);
        ui.add(
            TextEdit::singleline(file_filter)
                .desired_width(f32::INFINITY)
                .hint_text("Filtrar arquivos no workspace..."),
        );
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
                                let resp = ui.selectable_label(
                                    false,
                                    RichText::new(label)
                                        .small()
                                        .strong()
                                        .color(to_color(palette.text_primary)),
                                );
                                if resp.clicked() {
                                    toggle_dir = Some(entry.relative_path.clone());
                                }
                                attach_entry_context_menu(
                                    &resp,
                                    crud,
                                    &entry.full_path,
                                    &entry.name,
                                );
                            } else {
                                let lang = LanguageId::from_path(Some(&entry.full_path));
                                ui.label(
                                    RichText::new(format!("{indent} {}", lang.short_badge()))
                                        .monospace()
                                        .small()
                                        .color(to_color(lang.badge_color())),
                                );
                                let resp = ui.selectable_label(
                                    false,
                                    RichText::new(&entry.name)
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                );
                                if resp.clicked() {
                                    action = Some(SidebarAction::OpenFile {
                                        path: entry.full_path.clone(),
                                        line: None,
                                        col: None,
                                    });
                                }
                                attach_entry_context_menu(
                                    &resp,
                                    crud,
                                    &entry.full_path,
                                    &entry.name,
                                );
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
        ui.add_space(10.0);
        Frame::new()
            .fill(to_color(palette.bg_elevated).linear_multiply(0.5))
            .stroke(Stroke::new(0.5, to_color(palette.border)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Nenhum projeto aberto")
                        .strong()
                        .small()
                        .color(to_color(palette.text_primary)),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Clique em 'Abrir Pasta...' (Ctrl+O) ou arraste uma pasta para esta janela.",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
            });

        if !recent_workspaces.is_empty() {
            ui.add_space(12.0);
            ui.label(
                RichText::new("PROJETOS RECENTES")
                    .small()
                    .strong()
                    .color(to_color(palette.text_muted)),
            );
            ui.add_space(4.0);
            for recent in recent_workspaces {
                let pb = PathBuf::from(recent);
                let folder_name = pb
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(recent.as_str());
                if ui
                    .selectable_label(
                        false,
                        RichText::new(folder_name)
                            .small()
                            .strong()
                            .color(to_color(palette.accent_secondary)),
                    )
                    .on_hover_text(recent)
                    .clicked()
                {
                    action = Some(SidebarAction::OpenWorkspace(pb));
                }
            }
        }
    }

    action
}

fn attach_entry_context_menu(
    resp: &egui::Response,
    crud: &mut ExplorerCrudState,
    full_path: &std::path::Path,
    name: &str,
) {
    resp.context_menu(|ui| {
        if ui.button("Renomear...").clicked() {
            crud.prompt = Some(ExplorerPrompt::Rename {
                target: full_path.to_path_buf(),
                original_name: name.to_owned(),
            });
            name.clone_into(&mut crud.input);
            ui.close();
        }
        if ui.button("Excluir...").clicked() {
            crud.prompt = Some(ExplorerPrompt::ConfirmDelete {
                target: full_path.to_path_buf(),
                display: name.to_owned(),
            });
            ui.close();
        }
    });
}

#[allow(clippy::too_many_lines)]
fn render_crud_prompt(
    ui: &mut egui::Ui,
    crud: &mut ExplorerCrudState,
    ws: &mut LazyFileTree,
    palette: ThemePalette,
) -> Option<SidebarAction> {
    let prompt = crud.prompt.clone()?;
    let mut action = None;
    let mut dismiss = false;

    ui.add_space(4.0);
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .stroke(Stroke::new(0.8, to_color(palette.accent)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| match prompt {
            ExplorerPrompt::NewFile => {
                ui.label(RichText::new("Novo arquivo (caminho relativo):").small().strong());
                let resp = ui.add(
                    TextEdit::singleline(&mut crud.input)
                        .desired_width(f32::INFINITY)
                        .hint_text("ex.: src/novo.rs"),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.small_button("Criar").clicked() || enter {
                        let rel = crud.input.trim();
                        if !rel.is_empty() {
                            match safe_resolve(ws.root(), std::path::Path::new(rel)) {
                                Ok(full) => {
                                    if let Some(parent) = full.parent() {
                                        let _ = fs::create_dir_all(parent);
                                    }
                                    match fs::write(&full, "") {
                                        Ok(()) => {
                                            let _ = ws.refresh();
                                            action = Some(SidebarAction::OpenFile {
                                                path: full,
                                                line: None,
                                                col: None,
                                            });
                                        }
                                        Err(e) => {
                                            action = Some(SidebarAction::Notice(format!(
                                                "Erro ao criar arquivo: {e}"
                                            )));
                                        }
                                    }
                                }
                                Err(e) => {
                                    action = Some(SidebarAction::Notice(format!(
                                        "Caminho bloqueado: {e}"
                                    )));
                                }
                            }
                            dismiss = true;
                        }
                    }
                    if ui.small_button("Cancelar").clicked() {
                        dismiss = true;
                    }
                });
            }
            ExplorerPrompt::NewFolder => {
                ui.label(RichText::new("Nova pasta (caminho relativo):").small().strong());
                let resp = ui.add(
                    TextEdit::singleline(&mut crud.input)
                        .desired_width(f32::INFINITY)
                        .hint_text("ex.: src/components"),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.small_button("Criar").clicked() || enter {
                        let rel = crud.input.trim();
                        if !rel.is_empty() {
                            match safe_resolve(ws.root(), std::path::Path::new(rel)) {
                                Ok(full) => match fs::create_dir_all(&full) {
                                    Ok(()) => {
                                        let _ = ws.refresh();
                                        action = Some(SidebarAction::Notice(format!(
                                            "Pasta criada: {rel}"
                                        )));
                                    }
                                    Err(e) => {
                                        action = Some(SidebarAction::Notice(format!(
                                            "Erro ao criar pasta: {e}"
                                        )));
                                    }
                                },
                                Err(e) => {
                                    action = Some(SidebarAction::Notice(format!(
                                        "Caminho bloqueado: {e}"
                                    )));
                                }
                            }
                            dismiss = true;
                        }
                    }
                    if ui.small_button("Cancelar").clicked() {
                        dismiss = true;
                    }
                });
            }
            ExplorerPrompt::Rename {
                target,
                original_name,
            } => {
                ui.label(
                    RichText::new(format!("Renomear '{original_name}':"))
                        .small()
                        .strong(),
                );
                let resp =
                    ui.add(TextEdit::singleline(&mut crud.input).desired_width(f32::INFINITY));
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.small_button("Salvar").clicked() || enter {
                        let next_name = crud.input.trim();
                        if !next_name.is_empty()
                            && !next_name.contains('/')
                            && !next_name.contains('\\')
                            && let Some(parent) = target.parent()
                        {
                            let dest = parent.join(next_name);
                            match fs::rename(&target, &dest) {
                                Ok(()) => {
                                    let _ = ws.refresh();
                                    action = Some(SidebarAction::Notice(format!(
                                        "Renomeado para {next_name}."
                                    )));
                                }
                                Err(e) => {
                                    action = Some(SidebarAction::Notice(format!(
                                        "Erro ao renomear: {e}"
                                    )));
                                }
                            }
                        }
                        dismiss = true;
                    }
                    if ui.small_button("Cancelar").clicked() {
                        dismiss = true;
                    }
                });
            }
            ExplorerPrompt::ConfirmDelete { target, display } => {
                ui.label(
                    RichText::new(format!("Excluir '{display}' do disco?"))
                        .small()
                        .strong()
                        .color(to_color(palette.danger)),
                );
                ui.horizontal(|ui| {
                    if ui.small_button("Confirmar exclusão").clicked() {
                        let res = if target.is_dir() {
                            fs::remove_dir_all(&target)
                        } else {
                            fs::remove_file(&target)
                        };
                        match res {
                            Ok(()) => {
                                let _ = ws.refresh();
                                action = Some(SidebarAction::Notice(format!(
                                    "'{display}' excluído."
                                )));
                            }
                            Err(e) => {
                                action = Some(SidebarAction::Notice(format!(
                                    "Erro ao excluir: {e}"
                                )));
                            }
                        }
                        dismiss = true;
                    }
                    if ui.small_button("Cancelar").clicked() {
                        dismiss = true;
                    }
                });
            }
        });

    if dismiss {
        crud.prompt = None;
        crud.input.clear();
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
            RichText::new("Abra um workspace (Ctrl+O) para buscar nos arquivos.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return None;
    };

    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(&mut search.query)
                .desired_width((ui.available_width() - 62.0).max(80.0))
                .hint_text("Buscar texto..."),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button("Buscar").clicked() || enter) && !search.running {
            search.trigger(ws.root().to_path_buf(), ui.ctx().clone());
        }
    });
    ui.horizontal(|ui| {
        ui.toggle_value(&mut search.case_sensitive, "Aa");
        ui.toggle_value(&mut search.show_replace, "Substituir Global");
    });

    if search.show_replace {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut search.replace_with)
                    .desired_width((ui.available_width() - 88.0).max(70.0))
                    .hint_text("Substituir por..."),
            );
            if ui
                .add_enabled(
                    !search.query.trim().is_empty(),
                    egui::Button::new("Aplicar").small(),
                )
                .clicked()
            {
                let rep = replace_in_workspace(
                    ws.root(),
                    search.query.trim(),
                    &search.replace_with,
                    search.case_sensitive,
                );
                action = Some(SidebarAction::Notice(format!(
                    "Substituídas {} ocorrência(s) em {} arquivo(s).",
                    rep.occurrences_replaced, rep.files_modified
                )));
                search.trigger(ws.root().to_path_buf(), ui.ctx().clone());
            }
        });
    }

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
