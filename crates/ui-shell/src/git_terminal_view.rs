use crate::to_color;
use creatingj_git_client::{GitSummary, diff_file, load_summary, stage_file, unstage_file};
use creatingj_settings::ThemePalette;
use creatingj_terminal::{TerminalOrigin, TerminalSession};
use eframe::egui::{self, RichText, ScrollArea, TextEdit};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct GitUiState {
    pub summary: Option<GitSummary>,
    pub last_error: Option<String>,
}

impl GitUiState {
    pub fn refresh(&mut self, root: &Path) {
        match load_summary(root) {
            Ok(summary) => {
                self.summary = Some(summary);
                self.last_error = None;
            }
            Err(err) => {
                self.summary = None;
                self.last_error = Some(err.to_string());
            }
        }
    }
}

pub enum GitUiAction {
    ShowDiff(String),
    Notice(String),
}

pub fn render_git_tab(
    ui: &mut egui::Ui,
    git_state: &mut GitUiState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<GitUiAction> {
    let Some(root) = workspace_root else {
        ui.label(
            RichText::new("Abra um repositório Git para ver status e diffs.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return None;
    };

    let mut action = None;
    ui.horizontal(|ui| {
        if let Some(summary) = &git_state.summary {
            ui.label(
                RichText::new(format!("Branch: {}", summary.branch))
                    .strong()
                    .small()
                    .color(to_color(palette.accent)),
            );
        }
        if ui.small_button("Atualizar").clicked() {
            git_state.refresh(root);
        }
    });

    if let Some(err) = &git_state.last_error {
        ui.label(RichText::new(err).small().color(to_color(palette.warning)));
        return None;
    }

    let Some(summary) = git_state.summary.clone() else {
        ui.label(
            RichText::new("Clique em Atualizar para carregar o status Git.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return None;
    };

    ui.separator();
    if summary.files.is_empty() {
        ui.label(
            RichText::new("Working tree limpa.")
                .small()
                .color(to_color(palette.success)),
        );
        return None;
    }

    let mut refresh_needed = false;
    ScrollArea::vertical()
        .id_salt("creatingj_git_files")
        .show(ui, |ui| {
            for item in &summary.files {
                if let Some(row_action) =
                    render_git_file_row(ui, root, item, palette, &mut refresh_needed)
                {
                    action = Some(row_action);
                }
            }
        });

    if refresh_needed {
        git_state.refresh(root);
    }
    action
}

fn render_git_file_row(
    ui: &mut egui::Ui,
    root: &Path,
    item: &creatingj_git_client::GitFileStatus,
    palette: ThemePalette,
    refresh_needed: &mut bool,
) -> Option<GitUiAction> {
    let mut action = None;
    let rel_str = item.relative_path.to_string_lossy().replace('\\', "/");
    ui.horizontal(|ui| {
        let badge_color = if item.is_staged() {
            to_color(palette.success)
        } else {
            to_color(palette.warning)
        };
        ui.label(
            RichText::new(format!("[{}]", item.badge()))
                .monospace()
                .small()
                .color(badge_color),
        );
        ui.label(RichText::new(&rel_str).small());
    });
    ui.horizontal(|ui| {
        if item.is_staged() {
            if ui.small_button("Unstage").clicked() {
                match unstage_file(root, &item.relative_path) {
                    Ok(()) => *refresh_needed = true,
                    Err(err) => action = Some(GitUiAction::Notice(format!("Erro Git: {err}"))),
                }
            }
        } else if ui.small_button("Stage").clicked() {
            match stage_file(root, &item.relative_path) {
                Ok(()) => *refresh_needed = true,
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro Git: {err}"))),
            }
        }

        if ui.small_button("Diff").clicked() {
            match diff_file(root, &item.relative_path, item.is_staged()) {
                Ok(diff) => {
                    let text = if diff.trim().is_empty() {
                        format!("(Sem diff textual para {rel_str})")
                    } else {
                        diff
                    };
                    action = Some(GitUiAction::ShowDiff(text));
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro diff: {err}"))),
            }
        }
    });
    ui.add_space(4.0);
    action
}

pub fn render_terminal_tab(
    ui: &mut egui::Ui,
    terminal: &TerminalSession,
    command_input: &mut String,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;
    let running = terminal.is_running();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("[MANUAL]")
                .monospace()
                .small()
                .strong()
                .color(to_color(palette.accent)),
        );
        let resp = ui.add_enabled(
            !running && workspace_root.is_some(),
            TextEdit::singleline(command_input)
                .desired_width(340.0)
                .hint_text("Comando manual no workspace (ex: cargo test, git status)..."),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

        if !running {
            if (ui.button("Executar").clicked() || enter)
                && let Some(root) = workspace_root
            {
                let cmd = command_input.trim().to_owned();
                if !cmd.is_empty() {
                    let ctx = ui.ctx().clone();
                    let cwd: PathBuf = root.to_path_buf();
                    match terminal.run_command(
                        root,
                        &cwd,
                        &cmd,
                        TerminalOrigin::UserManual,
                        move || ctx.request_repaint(),
                    ) {
                        Ok(()) => command_input.clear(),
                        Err(err) => notice = Some(format!("Erro terminal: {err}")),
                    }
                }
            }
        } else if ui.button("Cancelar").clicked() {
            terminal.cancel();
            notice = Some("Comando cancelado pelo usuário.".to_owned());
        }

        if ui.small_button("Limpar").clicked() {
            terminal.clear();
        }
    });

    ui.separator();
    let lines = terminal.lines_snapshot();
    ScrollArea::vertical()
        .id_salt("creatingj_terminal_output")
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if lines.is_empty() {
                let hint = if workspace_root.is_some() {
                    "Terminal isolado pronto (0% CPU em repouso até você executar um comando)."
                } else {
                    "Abra um workspace para executar comandos no terminal integrado."
                };
                ui.label(
                    RichText::new(hint)
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            } else {
                for line in lines {
                    let color = if line.is_stderr {
                        to_color(palette.danger)
                    } else {
                        to_color(palette.text_primary)
                    };
                    ui.label(RichText::new(line.text).monospace().small().color(color));
                }
            }
        });

    notice
}
