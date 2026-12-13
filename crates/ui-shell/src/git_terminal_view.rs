use crate::design_system::{SmallIcon, ds_small_icon_button};
use crate::to_color;
use creatingj_ai_client::CreatingJApiClient;
use creatingj_ai_client::redact::redact_secrets;
use creatingj_ai_client::storage::StoredSession;
use creatingj_git_client::{
    CommitGraphRow, GitSummary, SideBySideRow, StashEntry, checkout_branch, cherry_pick_commit,
    commit, create_branch_from_current, diff_against_branch, diff_file, fetch, list_stashes,
    load_commit_graph, load_summary, pull, push, side_by_side_file_diff, stage_all, stage_file,
    staged_diff_for_commit, stash_apply, stash_drop, stash_pop, stash_push, unstage_file,
};
use creatingj_settings::{PlatformSettings, ThemePalette};
use creatingj_terminal::{TerminalOrigin, TerminalSession};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct GitUiState {
    pub summary: Option<GitSummary>,
    pub stashes: Vec<StashEntry>,
    pub commit_graph: Vec<CommitGraphRow>,
    pub last_error: Option<String>,
    pub commit_message: String,
    pub new_branch_name: String,
    pub stash_message: String,
    pub show_new_branch: bool,
    pub show_history: bool,
    pub show_stashes: bool,
    pub show_graph: bool,
    pub ai_commit_busy: bool,
    ai_commit_rx: Option<Receiver<Result<String, String>>>,
}

impl GitUiState {
    pub fn refresh(&mut self, root: &Path) {
        match load_summary(root) {
            Ok(summary) => {
                self.summary = Some(summary);
                self.stashes = list_stashes(root);
                self.commit_graph = load_commit_graph(root, 25);
                self.last_error = None;
            }
            Err(err) => {
                self.summary = None;
                self.stashes.clear();
                self.commit_graph.clear();
                self.last_error = Some(err.to_string());
            }
        }
    }

    pub fn poll_ai_commit(&mut self) -> Option<String> {
        let rx = self.ai_commit_rx.as_ref()?;
        match rx.try_recv() {
            Ok(Ok(msg)) => {
                self.ai_commit_rx = None;
                self.ai_commit_busy = false;
                self.commit_message = msg;
                Some("Mensagem de commit gerada com IA!".to_owned())
            }
            Ok(Err(err)) => {
                self.ai_commit_rx = None;
                self.ai_commit_busy = false;
                Some(format!("Erro ao gerar commit com IA: {err}"))
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.ai_commit_rx = None;
                self.ai_commit_busy = false;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    pub fn trigger_ai_commit_message(
        &mut self,
        root: &Path,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        if self.ai_commit_busy {
            return;
        }
        let Ok(diff) = staged_diff_for_commit(root, 10_000) else {
            return;
        };
        if diff.trim().is_empty() {
            return;
        }
        self.ai_commit_busy = true;
        let safe_diff = redact_secrets(&diff);
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.ai_commit_rx = Some(rx);

        thread::spawn(move || {
            let prompt = format!(
                "Gere UMA única linha curta de mensagem de commit no padrão Conventional Commits em português do Brasil para o diff abaixo. \
                 Responda SOMENTE com a linha de commit, sem aspas nem explicações.\n\n```diff\n{safe_diff}\n```"
            );
            let res = CreatingJApiClient::new(&api_url)
                .and_then(|api| api.ask_one_shot(&token, "Commit IA", &prompt))
                .map(|raw| {
                    raw.lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty() && !l.starts_with("```"))
                        .unwrap_or("")
                        .trim_matches('`')
                        .to_owned()
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }
}

pub enum GitUiAction {
    ShowDiff(String),
    ShowSideBySideDiff {
        title: String,
        rows: Vec<SideBySideRow>,
    },
    Notice(String),
}

#[allow(clippy::too_many_lines)]
pub fn render_git_tab(
    ui: &mut egui::Ui,
    git_state: &mut GitUiState,
    workspace_root: Option<&Path>,
    ai_session: Option<&StoredSession>,
    platform_cfg: &PlatformSettings,
    palette: ThemePalette,
) -> Option<GitUiAction> {
    let Some(root) = workspace_root else {
        ui.label(
            RichText::new("Abra um repositório Git (Ctrl+O) para versionamento e linhagem de branches.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return None;
    };

    let mut action = None;
    let mut refresh_needed = false;

    ui.horizontal_wrapped(|ui| {
        if ds_small_icon_button(ui, SmallIcon::Refresh, "Atualizar Git", palette).clicked() {
            refresh_needed = true;
        }
        if ui.small_button("+ Branch").on_hover_text("Criar nova branch registrando origem exata").clicked() {
            git_state.show_new_branch = !git_state.show_new_branch;
        }
        if ui.small_button("Fetch").clicked() {
            match fetch(root) {
                Ok(_) => {
                    refresh_needed = true;
                    action = Some(GitUiAction::Notice("Git fetch concluído.".to_owned()));
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro fetch: {err}"))),
            }
        }
        if ui.small_button("Pull").clicked() {
            match pull(root) {
                Ok(_) => {
                    refresh_needed = true;
                    action = Some(GitUiAction::Notice("Git pull concluído.".to_owned()));
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro pull: {err}"))),
            }
        }
        if ui.small_button("Push").clicked() {
            match push(root) {
                Ok(_) => {
                    refresh_needed = true;
                    action = Some(GitUiAction::Notice("Git push concluído.".to_owned()));
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro push: {err}"))),
            }
        }
        let stash_label = if git_state.stashes.is_empty() {
            "Stash".to_owned()
        } else {
            format!("Stash ({})", git_state.stashes.len())
        };
        if ui
            .selectable_label(git_state.show_stashes, RichText::new(stash_label).small())
            .clicked()
        {
            git_state.show_stashes = !git_state.show_stashes;
        }
        if ui
            .selectable_label(git_state.show_graph, RichText::new("Grafo").small())
            .clicked()
        {
            git_state.show_graph = !git_state.show_graph;
        }
    });

    if git_state.show_new_branch {
        ui.add_space(4.0);
        Frame::new()
            .fill(to_color(palette.bg_elevated))
            .stroke(Stroke::new(0.8, to_color(palette.accent)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Nova branch (origem salva automaticamente):")
                        .small()
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut git_state.new_branch_name)
                        .desired_width(f32::INFINITY)
                        .hint_text("ex.: feat/meu-recurso"),
                );
                ui.horizontal(|ui| {
                    if ui.small_button("Criar & Trocar").clicked() {
                        match create_branch_from_current(root, &git_state.new_branch_name) {
                            Ok(origin) => {
                                let parent = origin
                                    .parent_branch
                                    .as_deref()
                                    .unwrap_or("HEAD");
                                action = Some(GitUiAction::Notice(format!(
                                    "Branch '{}' criada a partir de '{}'.",
                                    origin.branch, parent
                                )));
                                git_state.new_branch_name.clear();
                                git_state.show_new_branch = false;
                                refresh_needed = true;
                            }
                            Err(err) => {
                                action = Some(GitUiAction::Notice(format!("Erro branch: {err}")));
                            }
                        }
                    }
                    if ui.small_button("Cancelar").clicked() {
                        git_state.show_new_branch = false;
                    }
                });
            });
    }

    if let Some(err) = &git_state.last_error {
        ui.label(RichText::new(err).small().color(to_color(palette.warning)));
        if refresh_needed {
            git_state.refresh(root);
        }
        return action;
    }

    let Some(summary) = git_state.summary.clone() else {
        if refresh_needed {
            git_state.refresh(root);
        }
        return action;
    };

    // Exclusive CreatingJ Branch Origin / Lineage Card
    ui.add_space(4.0);
    Frame::new()
        .fill(to_color(palette.bg_elevated).linear_multiply(0.7))
        .stroke(Stroke::new(0.8, to_color(palette.accent_secondary)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("BRANCH:")
                        .small()
                        .strong()
                        .color(to_color(palette.text_muted)),
                );
                let mut selected_branch = summary.branch.clone();
                egui::ComboBox::from_id_salt("creatingj_git_branch_select")
                    .selected_text(
                        RichText::new(&selected_branch)
                            .monospace()
                            .small()
                            .strong()
                            .color(to_color(palette.accent)),
                    )
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for b in &summary.branches {
                            if ui.selectable_value(&mut selected_branch, b.clone(), b).clicked()
                                && b != &summary.branch
                            {
                                match checkout_branch(root, b) {
                                    Ok(()) => {
                                        refresh_needed = true;
                                        action = Some(GitUiAction::Notice(format!(
                                            "Trocou para branch '{b}'."
                                        )));
                                    }
                                    Err(err) => {
                                        action = Some(GitUiAction::Notice(format!(
                                            "Erro checkout: {err}"
                                        )));
                                    }
                                }
                            }
                        }
                    });
            });

            if let Some(parent) = &summary.origin.parent_branch {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!(
                        "Origem: {parent}  [{}]",
                        summary.origin.source.label()
                    ))
                    .small()
                    .strong()
                    .color(to_color(palette.accent_secondary)),
                );
                let chain = summary.origin.lineage_chain.join(" → ");
                ui.label(
                    RichText::new(chain)
                        .monospace()
                        .small()
                        .color(to_color(palette.text_primary)),
                );
                let base_tag = summary
                    .origin
                    .base_commit
                    .as_deref()
                    .map_or(String::new(), |sha| format!(" · base {sha}"));
                ui.label(
                    RichText::new(format!(
                        "+{} à frente · -{} atrás{base_tag}",
                        summary.origin.ahead, summary.origin.behind
                    ))
                    .small()
                    .color(to_color(palette.text_muted)),
                );
                if ui
                    .small_button(format!("Diff vs {parent}"))
                    .on_hover_text("Compara todas as alterações da branch atual contra sua branch de origem")
                    .clicked()
                {
                    match diff_against_branch(root, parent) {
                        Ok(diff) => {
                            let text = if diff.trim().is_empty() {
                                format!("(Sem diferenças entre '{}' e '{parent}')", summary.branch)
                            } else {
                                diff
                            };
                            action = Some(GitUiAction::ShowDiff(text));
                        }
                        Err(err) => {
                            action = Some(GitUiAction::Notice(format!("Erro diff origem: {err}")));
                        }
                    }
                }
            } else {
                ui.label(
                    RichText::new(format!("Origem: {}", summary.origin.source.label()))
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            }
        });

    // Commit box (IntelliJ style)
    ui.add_space(6.0);
    ui.add(
        TextEdit::multiline(&mut git_state.commit_message)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text("Mensagem de commit..."),
    );
    ui.horizontal(|ui| {
        if ui.small_button("Stage All").clicked() {
            match stage_all(root) {
                Ok(()) => refresh_needed = true,
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro stage all: {err}"))),
            }
        }
        let can_commit = !git_state.commit_message.trim().is_empty();
        if ui
            .add_enabled(
                can_commit,
                egui::Button::new(
                    RichText::new("Commit")
                        .small()
                        .strong()
                        .color(to_color(palette.success)),
                ),
            )
            .clicked()
        {
            match commit(root, &git_state.commit_message) {
                Ok(_) => {
                    git_state.commit_message.clear();
                    refresh_needed = true;
                    action = Some(GitUiAction::Notice("Commit criado com sucesso!".to_owned()));
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro commit: {err}"))),
            }
        }
        if let Some(sess) = ai_session
            && ui
                .add_enabled(
                    !git_state.ai_commit_busy,
                    egui::Button::new(
                        RichText::new(if git_state.ai_commit_busy {
                            "Gerando..."
                        } else {
                            "IA Msg"
                        })
                        .small()
                        .color(to_color(palette.accent)),
                    ),
                )
                .on_hover_text("Gerar mensagem de commit via CreatingJ IA")
                .clicked()
        {
            git_state.trigger_ai_commit_message(root, platform_cfg, sess, ui.ctx().clone());
        }
        ui.toggle_value(&mut git_state.show_history, "Log");
    });

    ui.separator();

    if git_state.show_history {
        ui.label(
            RichText::new("ÚLTIMOS COMMITS")
                .small()
                .strong()
                .color(to_color(palette.text_muted)),
        );
        ScrollArea::vertical()
            .id_salt("creatingj_git_log")
            .max_height(150.0)
            .show(ui, |ui| {
                for c in &summary.recent_commits {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&c.short_hash)
                                .monospace()
                                .small()
                                .color(to_color(palette.accent)),
                        );
                        ui.label(
                            RichText::new(&c.subject)
                                .small()
                                .color(to_color(palette.text_primary)),
                        );
                    });
                    ui.label(
                        RichText::new(format!("{} · {}", c.author, c.date))
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                    ui.add_space(3.0);
                }
            });
        ui.separator();
    }

    if git_state.show_stashes {
        if let Some(stash_act) =
            render_git_stash_section(ui, root, git_state, palette, &mut refresh_needed)
        {
            action = Some(stash_act);
        }
        ui.separator();
    }

    if git_state.show_graph {
        if let Some(graph_act) =
            render_commit_graph_section(ui, root, &git_state.commit_graph, palette, &mut refresh_needed)
        {
            action = Some(graph_act);
        }
        ui.separator();
    }

    if summary.files.is_empty() {
        ui.label(
            RichText::new("Working tree limpa.")
                .small()
                .color(to_color(palette.success)),
        );
    } else {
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
    }

    if refresh_needed {
        git_state.refresh(root);
    }
    action
}

pub fn render_colored_diff(ui: &mut egui::Ui, diff_text: &str, palette: ThemePalette) {
    ScrollArea::vertical()
        .id_salt("creatingj_output_scroll")
        .show(ui, |ui| {
            if diff_text.is_empty() {
                ui.label(
                    RichText::new("Logs redigidos e visualização colorida de Git Diff aparecerão aqui.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }
            for line in diff_text.lines() {
                let color = if line.starts_with('+') && !line.starts_with("+++") {
                    to_color(palette.success)
                } else if line.starts_with('-') && !line.starts_with("---") {
                    to_color(palette.danger)
                } else if line.starts_with("@@") {
                    to_color(palette.accent_secondary)
                } else if line.starts_with("diff ") || line.starts_with("index ") {
                    to_color(palette.accent)
                } else {
                    to_color(palette.text_primary)
                };
                ui.label(RichText::new(line).monospace().small().color(color));
            }
        });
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
        if ui
            .small_button("Lado a Lado")
            .on_hover_text("Abrir Diff Side-by-Side (Antes | Depois)")
            .clicked()
        {
            match side_by_side_file_diff(root, &item.relative_path, "HEAD") {
                Ok(rows) => {
                    action = Some(GitUiAction::ShowSideBySideDiff {
                        title: rel_str.clone(),
                        rows,
                    });
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro diff side-by-side: {err}"))),
            }
        }
    });
    ui.add_space(4.0);
    action
}

pub enum TerminalUiAction {
    Notice(String),
    ExplainWithAi(String),
}

fn render_git_stash_section(
    ui: &mut egui::Ui,
    root: &Path,
    git_state: &mut GitUiState,
    palette: ThemePalette,
    refresh_needed: &mut bool,
) -> Option<GitUiAction> {
    let mut action = None;
    ui.label(
        RichText::new("GIT STASH")
            .small()
            .strong()
            .color(to_color(palette.text_muted)),
    );
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut git_state.stash_message)
                .desired_width((ui.available_width() - 64.0).max(90.0))
                .hint_text("Mensagem do stash..."),
        );
        if ui.small_button("+ Salvar").clicked() {
            match stash_push(root, &git_state.stash_message) {
                Ok(_) => {
                    git_state.stash_message.clear();
                    *refresh_needed = true;
                    action = Some(GitUiAction::Notice("Alterações salvas no Stash.".to_owned()));
                }
                Err(err) => action = Some(GitUiAction::Notice(format!("Erro stash: {err}"))),
            }
        }
    });
    if git_state.stashes.is_empty() {
        ui.label(
            RichText::new("Nenhum stash salvo.")
                .small()
                .color(to_color(palette.text_muted)),
        );
    } else {
        for entry in git_state.stashes.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&entry.reference)
                        .monospace()
                        .small()
                        .color(to_color(palette.accent)),
                );
                ui.label(RichText::new(&entry.message).small());
            });
            ui.horizontal(|ui| {
                if ui.small_button("Apply").clicked() {
                    match stash_apply(root, &entry.reference) {
                        Ok(_) => {
                            *refresh_needed = true;
                            action = Some(GitUiAction::Notice("Stash aplicado.".to_owned()));
                        }
                        Err(e) => action = Some(GitUiAction::Notice(format!("Erro apply: {e}"))),
                    }
                }
                if ui.small_button("Pop").clicked() {
                    match stash_pop(root, &entry.reference) {
                        Ok(_) => {
                            *refresh_needed = true;
                            action = Some(GitUiAction::Notice("Stash aplicado e removido.".to_owned()));
                        }
                        Err(e) => action = Some(GitUiAction::Notice(format!("Erro pop: {e}"))),
                    }
                }
                if ui
                    .small_button(RichText::new("Drop").small().color(to_color(palette.danger)))
                    .clicked()
                {
                    match stash_drop(root, &entry.reference) {
                        Ok(_) => {
                            *refresh_needed = true;
                            action = Some(GitUiAction::Notice("Stash removido.".to_owned()));
                        }
                        Err(e) => action = Some(GitUiAction::Notice(format!("Erro drop: {e}"))),
                    }
                }
            });
        }
    }
    action
}

fn render_commit_graph_section(
    ui: &mut egui::Ui,
    root: &Path,
    rows: &[CommitGraphRow],
    palette: ThemePalette,
    refresh_needed: &mut bool,
) -> Option<GitUiAction> {
    let mut action = None;
    ui.label(
        RichText::new("GRAFO DE BRANCHES & COMMITS")
            .small()
            .strong()
            .color(to_color(palette.text_muted)),
    );
    let lane_colors = [
        to_color(palette.accent),
        to_color(palette.success),
        to_color(palette.accent_secondary),
        to_color(palette.danger),
        egui::Color32::from_rgb(186, 134, 245),
        egui::Color32::from_rgb(90, 210, 215),
    ];

    ScrollArea::vertical()
        .id_salt("creatingj_git_commit_graph")
        .max_height(185.0)
        .show(ui, |ui| {
            for row in rows {
                let color = lane_colors[row.lane % lane_colors.len()];
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(42.0, 20.0), egui::Sense::hover());
                    if ui.is_rect_visible(rect) {
                        let p = ui.painter();
                        #[allow(clippy::cast_precision_loss)]
                        let cx = rect.left() + 8.0 + (row.lane as f32) * 7.0;
                        p.line_segment(
                            [egui::pos2(cx, rect.top()), egui::pos2(cx, rect.bottom())],
                            Stroke::new(1.5, color.linear_multiply(0.55)),
                        );
                        p.circle_filled(egui::pos2(cx, rect.center().y), 3.6, color);
                    }
                    ui.label(
                        RichText::new(&row.short_hash)
                            .monospace()
                            .small()
                            .color(color),
                    );
                    for r in row.refs.iter().take(2) {
                        Frame::new()
                            .fill(color.linear_multiply(0.18))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(4, 0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(r).small().monospace().color(color));
                            });
                    }
                    let resp = ui
                        .add(
                            egui::Label::new(
                                RichText::new(&row.subject)
                                    .small()
                                    .color(to_color(palette.text_primary)),
                            )
                            .truncate(),
                        )
                        .on_hover_text(format!(
                            "{} · {}\n{}",
                            row.author, row.relative_date, row.subject
                        ));
                    resp.context_menu(|ui| {
                        if ui.button("Cherry-pick este commit").clicked() {
                            match cherry_pick_commit(root, &row.hash) {
                                Ok(_) => {
                                    *refresh_needed = true;
                                    action = Some(GitUiAction::Notice(format!(
                                        "Cherry-pick de {} aplicado.",
                                        row.short_hash
                                    )));
                                }
                                Err(e) => {
                                    action = Some(GitUiAction::Notice(format!(
                                        "Erro cherry-pick: {e}"
                                    )));
                                }
                            }
                            ui.close();
                        }
                    });
                });
            }
        });
    action
}

pub fn render_terminal_tab(
    ui: &mut egui::Ui,
    tab_id: u64,
    terminal: &TerminalSession,
    command_input: &mut String,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<TerminalUiAction> {
    let mut action = None;
    let running = terminal.is_running();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("[TERM]")
                .monospace()
                .small()
                .strong()
                .color(to_color(palette.accent)),
        );
        let resp = ui.add_enabled(
            !running && workspace_root.is_some(),
            TextEdit::singleline(command_input)
                .desired_width((ui.available_width() - 260.0).clamp(160.0, 380.0))
                .hint_text("Comando no workspace (ex: cargo test, pytest, git status)..."),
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
                        Err(err) => {
                            action = Some(TerminalUiAction::Notice(format!("Erro terminal: {err}")));
                        }
                    }
                }
            }
        } else if ui.button("Cancelar").clicked() {
            terminal.cancel();
            action = Some(TerminalUiAction::Notice(
                "Comando cancelado pelo usuário.".to_owned(),
            ));
        }

        if ui.small_button("Limpar").clicked() {
            terminal.clear();
        }
        let snapshot_for_ai = terminal.lines_snapshot();
        if !snapshot_for_ai.is_empty()
            && ui
                .small_button(
                    RichText::new("Explicar com IA")
                        .small()
                        .color(to_color(palette.accent)),
                )
                .on_hover_text("Enviar a saída recente do terminal para a CreatingJ IA diagnosticar")
                .clicked()
        {
            let tail: Vec<String> = snapshot_for_ai
                .iter()
                .rev()
                .take(40)
                .rev()
                .map(|l| l.text.clone())
                .collect();
            action = Some(TerminalUiAction::ExplainWithAi(tail.join("\n")));
        }
    });

    ui.separator();
    let lines = terminal.lines_snapshot();
    ScrollArea::vertical()
        .id_salt(("creatingj_terminal_output", tab_id))
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if lines.is_empty() {
                let hint = if workspace_root.is_some() {
                    "Terminal pronto (0% CPU em repouso até você executar um comando)."
                } else {
                    "Abra um workspace (Ctrl+O) para executar comandos no terminal integrado."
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

    action
}
