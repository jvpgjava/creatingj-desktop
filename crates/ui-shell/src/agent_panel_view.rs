use crate::editor_view::OpenTab;
use crate::to_color;
use creatingj_agent_bridge::{
    LocalProposalVerdict, evaluate_proposal_locally, sanitize_workspace_snapshots,
};
use creatingj_ai_client::CreatingJApiClient;
use creatingj_ai_client::models::{
    AgentRunDetail, CreateAgentRunRequest, ProjectSummary, RemoteTaskDetail, RemoteTaskSummary,
};
use creatingj_ai_client::redact::redact_secrets;
use creatingj_ai_client::storage::StoredSession;
use creatingj_settings::{PlatformSettings, ThemePalette};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightPanelTab {
    #[default]
    Chat,
    Agent,
    Memories,
    RemoteTasks,
}

pub enum AgentUiAction {
    RunApprovedCommand(String),
}

enum BridgeEvent {
    ProjectsLoaded(Vec<ProjectSummary>),
    RunCreated {
        detail: AgentRunDetail,
        auto_blocked_ids: Vec<String>,
    },
    ProposalDecided {
        proposal_id: String,
        status: String,
    },
    TasksLoaded(Vec<RemoteTaskSummary>),
    TaskDetailLoaded(RemoteTaskDetail),
    Error(String),
}

#[derive(Default)]
pub struct AgentAndTasksState {
    pub projects: Vec<ProjectSummary>,
    pub selected_project_id: Option<String>,
    pub goal_input: String,
    pub active_run: Option<AgentRunDetail>,
    pub auto_blocked_ids: Vec<String>,
    pub tasks: Vec<RemoteTaskSummary>,
    pub selected_task: Option<RemoteTaskDetail>,
    pub loading: bool,
    pub status_line: String,
    pub error_line: Option<String>,
    rx: Option<Receiver<BridgeEvent>>,
}

impl AgentAndTasksState {
    pub fn poll_events(&mut self) {
        let mut items = Vec::new();
        let mut closed = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => items.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
        }
        if closed {
            self.rx = None;
            self.loading = false;
        }
        for ev in items {
            self.apply_event(ev);
        }
    }

    fn apply_event(&mut self, event: BridgeEvent) {
        self.loading = false;
        match event {
            BridgeEvent::ProjectsLoaded(list) => {
                if self.selected_project_id.is_none() {
                    self.selected_project_id = list.first().map(|p| p.id.clone());
                }
                self.projects = list;
                "Projetos carregados.".clone_into(&mut self.status_line);
                self.error_line = None;
            }
            BridgeEvent::RunCreated {
                detail,
                auto_blocked_ids,
            } => {
                self.status_line = format!(
                    "Run criado ({} propostas, {} bloqueadas localmente).",
                    detail.proposals.len(),
                    auto_blocked_ids.len()
                );
                self.active_run = Some(detail);
                self.auto_blocked_ids = auto_blocked_ids;
                self.error_line = None;
            }
            BridgeEvent::ProposalDecided {
                proposal_id,
                status,
            } => {
                if let Some(run) = &mut self.active_run {
                    for p in &mut run.proposals {
                        if p.id == proposal_id {
                            p.approval_status.clone_from(&status);
                        }
                    }
                }
                self.status_line = format!("Decisão registrada ({status}).");
                self.error_line = None;
            }
            BridgeEvent::TasksLoaded(list) => {
                self.status_line = format!("{} tarefa(s) remota(s).", list.len());
                self.tasks = list;
                self.error_line = None;
            }
            BridgeEvent::TaskDetailLoaded(detail) => {
                self.status_line = format!("Tarefa {}", detail.task.status);
                self.selected_task = Some(detail);
                self.error_line = None;
            }
            BridgeEvent::Error(msg) => {
                self.error_line = Some(redact_secrets(&msg));
            }
        }
    }

    pub fn load_projects(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        self.loading = true;
        self.error_line = None;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| api.list_projects(&token));
            match res {
                Ok(page) => {
                    let _ = tx.send(BridgeEvent::ProjectsLoaded(page.items));
                }
                Err(err) => {
                    let _ = tx.send(BridgeEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn trigger_agent_run(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        workspace_root: PathBuf,
        open_tabs: &[OpenTab],
        ctx: egui::Context,
    ) {
        let goal = self.goal_input.trim().to_owned();
        let Some(project_id) = self.selected_project_id.clone() else {
            self.error_line = Some("Selecione um projeto CreatingJ primeiro.".to_owned());
            return;
        };
        if goal.is_empty() {
            return;
        }

        let candidates: Vec<(PathBuf, String)> = open_tabs
            .iter()
            .filter_map(|t| {
                let p = t.editor.file_path()?.to_path_buf();
                Some((p, t.editor.buffer().to_lf_string()))
            })
            .collect();
        let snapshots = sanitize_workspace_snapshots(
            &workspace_root,
            &candidates,
            cfg.max_context_bytes.min(32_768),
            8,
        );

        self.loading = true;
        self.error_line = None;
        "Planejando com o Agente CreatingJ...".clone_into(&mut self.status_line);
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                let mut detail = api.create_agent_run(
                    &token,
                    &project_id,
                    &CreateAgentRunRequest {
                        goal,
                        model_id: None,
                        workspace_files: snapshots,
                        include_project_rag: true,
                        rag_top_k: 6,
                    },
                )?;
                let mut auto_blocked = Vec::new();
                for prop in &mut detail.proposals {
                    if prop.approval_status.eq_ignore_ascii_case("PENDING")
                        && matches!(
                            evaluate_proposal_locally(&workspace_root, prop),
                            LocalProposalVerdict::AutoBlock(_)
                        )
                    {
                        let _ = api.decide_agent_proposal(
                            &token,
                            &project_id,
                            &detail.run.id,
                            &prop.id,
                            "REJECT",
                        );
                        "REJECTED".clone_into(&mut prop.approval_status);
                        auto_blocked.push(prop.id.clone());
                    }
                }
                Ok((detail, auto_blocked))
            });

            match res {
                Ok((detail, auto_blocked_ids)) => {
                    let _ = tx.send(BridgeEvent::RunCreated {
                        detail,
                        auto_blocked_ids,
                    });
                }
                Err(err) => {
                    let _ = tx.send(BridgeEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn decide_proposal(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        project_id: String,
        run_id: String,
        proposal_id: String,
        action: &str,
        ctx: egui::Context,
    ) {
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let act = action.to_owned();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                api.decide_agent_proposal(&token, &project_id, &run_id, &proposal_id, &act)
            });
            match res {
                Ok(()) => {
                    let status = if act == "APPROVE" {
                        "APPROVED"
                    } else {
                        "REJECTED"
                    };
                    let _ = tx.send(BridgeEvent::ProposalDecided {
                        proposal_id,
                        status: status.to_owned(),
                    });
                }
                Err(err) => {
                    let _ = tx.send(BridgeEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn refresh_tasks(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        self.loading = true;
        self.error_line = None;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| api.list_tasks(&token, 25));
            match res {
                Ok(resp) => {
                    let _ = tx.send(BridgeEvent::TasksLoaded(resp.items));
                }
                Err(err) => {
                    let _ = tx.send(BridgeEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn select_task(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        task_id: String,
        ctx: egui::Context,
    ) {
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url)
                .and_then(|api| api.get_task_detail(&token, &task_id));
            match res {
                Ok(detail) => {
                    let _ = tx.send(BridgeEvent::TaskDetailLoaded(detail));
                }
                Err(err) => {
                    let _ = tx.send(BridgeEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn decide_task_approval(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        task_id: String,
        approval_id: String,
        action: &str,
        ctx: egui::Context,
    ) {
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let act = action.to_owned();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                api.decide_task_approval(&token, &task_id, &approval_id, &act)?;
                api.get_task_detail(&token, &task_id)
            });
            match res {
                Ok(detail) => {
                    let _ = tx.send(BridgeEvent::TaskDetailLoaded(detail));
                }
                Err(err) => {
                    let _ = tx.send(BridgeEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_agent_tab(
    ui: &mut egui::Ui,
    state: &mut AgentAndTasksState,
    session: Option<&StoredSession>,
    cfg: &PlatformSettings,
    workspace_root: Option<&Path>,
    open_tabs: &[OpenTab],
    palette: ThemePalette,
) -> Option<AgentUiAction> {
    let Some(sess) = session else {
        ui.label(
            RichText::new("Entre na aba Chat IA (Email/Senha ou PKCE) para executar o Agente.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return None;
    };

    let mut action = None;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !state.loading,
                egui::Button::new("Carregar Projetos").small(),
            )
            .clicked()
        {
            state.load_projects(cfg, sess, ui.ctx().clone());
        }
    });

    if !state.projects.is_empty() {
        let current_name = state
            .selected_project_id
            .as_deref()
            .and_then(|id| state.projects.iter().find(|p| p.id == id))
            .map_or("Selecionar projeto", |p| p.name.as_str());
        egui::ComboBox::from_id_salt("creatingj_agent_project")
            .selected_text(current_name)
            .width(240.0)
            .show_ui(ui, |ui| {
                for p in &state.projects {
                    ui.selectable_value(
                        &mut state.selected_project_id,
                        Some(p.id.clone()),
                        &p.name,
                    );
                }
            });
    }

    ui.add_enabled(
        !state.loading,
        TextEdit::multiline(&mut state.goal_input)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text("Objetivo para o Agente propor alterações..."),
    );

    if ui
        .add_enabled(
            !state.loading && workspace_root.is_some() && state.selected_project_id.is_some(),
            egui::Button::new("Executar Agente"),
        )
        .clicked()
        && let Some(root) = workspace_root
    {
        state.trigger_agent_run(cfg, sess, root.to_path_buf(), open_tabs, ui.ctx().clone());
    }

    if let Some(err) = &state.error_line {
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    if !state.status_line.is_empty() {
        ui.label(
            RichText::new(&state.status_line)
                .small()
                .color(to_color(palette.text_muted)),
        );
    }

    if let Some(run) = state.active_run.clone() {
        ui.separator();
        let mut decision_cmd: Option<(String, String)> = None;
        ScrollArea::vertical()
            .id_salt("creatingj_agent_proposals")
            .show(ui, |ui| {
                for prop in &run.proposals {
                    let blocked = state.auto_blocked_ids.contains(&prop.id);
                    if let Some(cmd) =
                        render_proposal_card(ui, prop, blocked, palette, &mut decision_cmd)
                    {
                        action = Some(AgentUiAction::RunApprovedCommand(cmd));
                    }
                    ui.add_space(6.0);
                }
            });

        if let Some((prop_id, act)) = decision_cmd {
            state.decide_proposal(
                cfg,
                sess,
                run.run.project_id,
                run.run.id,
                prop_id,
                &act,
                ui.ctx().clone(),
            );
        }
    }

    action
}

fn render_proposal_card(
    ui: &mut egui::Ui,
    prop: &creatingj_ai_client::models::AgentToolProposal,
    blocked: bool,
    palette: ThemePalette,
    decision_cmd: &mut Option<(String, String)>,
) -> Option<String> {
    let mut run_cmd = None;
    Frame::new()
        .fill(to_color(palette.bg_editor))
        .stroke(Stroke::new(
            1.0,
            to_color(if blocked {
                palette.danger
            } else {
                palette.border
            }),
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "#{} {} [{}]",
                    prop.step_index, prop.tool_name, prop.approval_status
                ))
                .small()
                .strong(),
            );
            if let Some(path) = &prop.target_path {
                ui.label(RichText::new(format!("Arquivo: {path}")).small());
            }
            if let Some(cmd) = &prop.command_text {
                ui.label(
                    RichText::new(format!("Comando: {}", redact_secrets(cmd)))
                        .monospace()
                        .small(),
                );
            }
            if blocked {
                ui.label(
                    RichText::new("BLOQUEADA AUTOMATICAMENTE pela política local.")
                        .small()
                        .color(to_color(palette.danger)),
                );
            } else if prop.approval_status.eq_ignore_ascii_case("PENDING") {
                ui.horizontal(|ui| {
                    if ui.small_button("Aprovar").clicked() {
                        *decision_cmd = Some((prop.id.clone(), "APPROVE".to_owned()));
                    }
                    if ui.small_button("Recusar").clicked() {
                        *decision_cmd = Some((prop.id.clone(), "REJECT".to_owned()));
                    }
                });
            } else if prop.approval_status.eq_ignore_ascii_case("APPROVED")
                && let Some(cmd) = &prop.command_text
                && ui.small_button("Rodar no Terminal").clicked()
            {
                run_cmd = Some(cmd.clone());
            }
        });
    run_cmd
}

pub fn render_remote_tasks_tab(
    ui: &mut egui::Ui,
    state: &mut AgentAndTasksState,
    session: Option<&StoredSession>,
    cfg: &PlatformSettings,
    palette: ThemePalette,
) {
    let Some(sess) = session else {
        ui.label(
            RichText::new("Entre via PKCE na aba Chat IA para ver tarefas remotas (Mobile/Web).")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return;
    };

    if ui
        .add_enabled(
            !state.loading,
            egui::Button::new("Atualizar Tarefas").small(),
        )
        .clicked()
    {
        state.refresh_tasks(cfg, sess, ui.ctx().clone());
    }

    if let Some(err) = &state.error_line {
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    if !state.status_line.is_empty() {
        ui.label(
            RichText::new(&state.status_line)
                .small()
                .color(to_color(palette.text_muted)),
        );
    }

    let mut select_id: Option<String> = None;
    let mut approval_decision: Option<(String, String, String)> = None;

    ui.separator();
    ScrollArea::vertical()
        .id_salt("creatingj_remote_tasks")
        .show(ui, |ui| {
            for t in &state.tasks {
                let is_sel = state
                    .selected_task
                    .as_ref()
                    .is_some_and(|d| d.task.id == t.id);
                if ui
                    .selectable_label(is_sel, format!("[{}] {}", t.status, t.title))
                    .clicked()
                {
                    select_id = Some(t.id.clone());
                }
            }

            if let Some(detail) = &state.selected_task {
                render_task_detail_view(ui, detail, palette, &mut approval_decision);
            }
        });

    if let Some(task_id) = select_id {
        state.select_task(cfg, sess, task_id, ui.ctx().clone());
    } else if let Some((task_id, apr_id, act)) = approval_decision {
        state.decide_task_approval(cfg, sess, task_id, apr_id, &act, ui.ctx().clone());
    }
}

fn render_task_detail_view(
    ui: &mut egui::Ui,
    detail: &RemoteTaskDetail,
    palette: ThemePalette,
    approval_decision: &mut Option<(String, String, String)>,
) {
    ui.separator();
    ui.label(RichText::new(&detail.task.title).strong());
    ui.label(
        RichText::new(redact_secrets(&detail.task.instruction))
            .small()
            .color(to_color(palette.text_muted)),
    );

    for apr in &detail.approvals {
        if !apr.status.eq_ignore_ascii_case("PENDING") {
            continue;
        }
        ui.add_space(6.0);
        Frame::new()
            .fill(to_color(palette.bg_editor))
            .stroke(Stroke::new(1.0, to_color(palette.warning)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Aprovação pendente: {}", apr.tool_name))
                        .small()
                        .strong()
                        .color(to_color(palette.warning)),
                );
                if let Some(cmd) = &apr.command_text {
                    ui.label(RichText::new(redact_secrets(cmd)).monospace().small());
                }
                if let Some(diff) = &apr.diff_preview {
                    ui.label(RichText::new(redact_secrets(diff)).monospace().small());
                }
                ui.horizontal(|ui| {
                    if ui.small_button("Aprovar").clicked() {
                        *approval_decision =
                            Some((detail.task.id.clone(), apr.id.clone(), "APPROVE".to_owned()));
                    }
                    if ui.small_button("Recusar").clicked() {
                        *approval_decision =
                            Some((detail.task.id.clone(), apr.id.clone(), "REJECT".to_owned()));
                    }
                });
            });
    }

    if !detail.events.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Timeline:").small().strong());
        for ev in &detail.events {
            ui.label(
                RichText::new(format!(
                    "[{}] {}",
                    ev.event_type,
                    redact_secrets(&ev.message)
                ))
                .small()
                .color(to_color(palette.text_muted)),
            );
        }
    }
}
