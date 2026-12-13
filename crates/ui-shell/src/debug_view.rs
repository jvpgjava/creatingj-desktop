use crate::design_system::{ds_primary_button, ds_status_dot};
use crate::to_color;
use creatingj_settings::ThemePalette;
use creatingj_syntax::LanguageId;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunDebugConfig {
    pub name: String,
    pub language: &'static str,
    pub run_command: String,
    pub debug_command: String,
    pub debugger_kind: DebuggerKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebuggerKind {
    Pdb,
    GdbLldb,
    NodeInspect,
    JvmJdwp,
    Delve,
    Generic,
}

impl DebuggerKind {
    pub fn step_over_cmd(self) -> &'static str {
        match self {
            Self::Pdb | Self::GdbLldb | Self::Delve | Self::NodeInspect => "n",
            Self::JvmJdwp | Self::Generic => "next",
        }
    }

    pub fn step_into_cmd(self) -> &'static str {
        match self {
            Self::Pdb | Self::GdbLldb | Self::Delve | Self::NodeInspect => "s",
            Self::JvmJdwp | Self::Generic => "step",
        }
    }

    pub fn continue_cmd(self) -> &'static str {
        match self {
            Self::Pdb | Self::GdbLldb | Self::Delve | Self::NodeInspect => "c",
            Self::JvmJdwp | Self::Generic => "cont",
        }
    }

    pub fn backtrace_cmd(self) -> &'static str {
        match self {
            Self::Pdb => "w",
            Self::GdbLldb | Self::Delve | Self::NodeInspect => "bt",
            Self::JvmJdwp | Self::Generic => "where",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DebugOutputLine {
    pub is_stderr: bool,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct BreakpointItem {
    pub path: PathBuf,
    pub display_name: String,
    pub line: usize,
}

pub enum DebugUiAction {
    JumpToBreakpoint { path: PathBuf, line: usize },
    RemoveBreakpoint { path: PathBuf, line: usize },
    ClearAllBreakpoints,
    ExplainWithAi(String),
    Notice(String),
}

pub struct DebugPanelState {
    pub configs: Vec<RunDebugConfig>,
    pub selected_config: usize,
    pub command_input: String,
    running: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    lines: Arc<Mutex<Vec<DebugOutputLine>>>,
}

impl Default for DebugPanelState {
    fn default() -> Self {
        Self {
            configs: Vec::new(),
            selected_config: 0,
            command_input: String::new(),
            running: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            stdin: Arc::new(Mutex::new(None)),
            lines: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl DebugPanelState {
    pub fn refresh_configs(&mut self, root: &Path, active_file: Option<(&Path, LanguageId)>) {
        self.configs = discover_run_debug_configs(root, active_file);
        if self.selected_config >= self.configs.len() {
            self.selected_config = 0;
        }
    }

    pub fn active_config(&self) -> Option<&RunDebugConfig> {
        self.configs.get(self.selected_config)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    #[allow(clippy::too_many_lines)]
    pub fn start_debug(
        &mut self,
        root: &Path,
        command_str: &str,
        breakpoints: &[BreakpointItem],
        ctx: egui::Context,
    ) -> Result<(), String> {
        if self.is_running() {
            return Err("Já existe uma sessão de Debug em execução.".to_owned());
        }
        let trimmed = command_str.trim();
        if trimmed.is_empty() {
            return Err("Comando de debug vazio.".to_owned());
        }

        self.clear_output();
        self.push_line(false, format!("[DEBUG] Iniciando: {trimmed}"));
        if !breakpoints.is_empty() {
            self.push_line(
                false,
                format!(
                    "[DEBUG] {} breakpoint(s) ativo(s) no workspace.",
                    breakpoints.len()
                ),
            );
        }

        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", trimmed]);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000);
            }
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", trimmed]);
            c
        };
        cmd.current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut spawned = cmd.spawn().map_err(|e| format!("Falha ao iniciar debug: {e}"))?;
        let stdin_handle = spawned.stdin.take();
        let stdout_handle = spawned.stdout.take();
        let stderr_handle = spawned.stderr.take();

        if let Ok(mut guard) = self.stdin.lock() {
            *guard = stdin_handle;
        }
        if let Ok(mut guard) = self.child.lock() {
            *guard = Some(spawned);
        }
        self.running.store(true, Ordering::SeqCst);

        if let Some(out) = stdout_handle {
            let lines_arc = Arc::clone(&self.lines);
            let repaint_ctx = ctx.clone();
            thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    append_line(&lines_arc, false, line);
                    repaint_ctx.request_repaint();
                }
            });
        }
        if let Some(err) = stderr_handle {
            let lines_arc = Arc::clone(&self.lines);
            let repaint_ctx = ctx.clone();
            thread::spawn(move || {
                let reader = BufReader::new(err);
                for line in reader.lines().map_while(Result::ok) {
                    append_line(&lines_arc, true, line);
                    repaint_ctx.request_repaint();
                }
            });
        }

        let child_arc = Arc::clone(&self.child);
        let running_arc = Arc::clone(&self.running);
        let stdin_arc = Arc::clone(&self.stdin);
        let lines_arc = Arc::clone(&self.lines);
        thread::spawn(move || {
            loop {
                let done = if let Ok(mut guard) = child_arc.lock() {
                    if let Some(ch) = guard.as_mut() {
                        match ch.try_wait() {
                            Ok(Some(status)) => {
                                append_line(
                                    &lines_arc,
                                    false,
                                    format!("[DEBUG] Sessão encerrada ({status})."),
                                );
                                *guard = None;
                                true
                            }
                            Ok(None) => false,
                            Err(_) => {
                                *guard = None;
                                true
                            }
                        }
                    } else {
                        true
                    }
                } else {
                    true
                };
                if done {
                    if let Ok(mut s) = stdin_arc.lock() {
                        *s = None;
                    }
                    running_arc.store(false, Ordering::SeqCst);
                    ctx.request_repaint();
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(120));
            }
        });

        Ok(())
    }

    pub fn send_input(&self, text: &str) -> Result<(), String> {
        let mut guard = self
            .stdin
            .lock()
            .map_err(|_| "Falha ao acessar stdin do debug.".to_owned())?;
        let Some(stdin) = guard.as_mut() else {
            return Err("Nenhuma sessão de debug ativa.".to_owned());
        };
        writeln!(stdin, "{text}").map_err(|e| format!("Erro ao enviar comando ao debug: {e}"))?;
        let _ = stdin.flush();
        self.push_line(false, format!("> {text}"));
        Ok(())
    }

    pub fn stop(&self) {
        if let Ok(mut s) = self.stdin.lock() {
            *s = None;
        }
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut ch) = guard.take()
        {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        self.running.store(false, Ordering::SeqCst);
        self.push_line(false, "[DEBUG] Processo interrompido pelo usuário.".to_owned());
    }

    pub fn clear_output(&self) {
        if let Ok(mut guard) = self.lines.lock() {
            guard.clear();
        }
    }

    fn push_line(&self, is_stderr: bool, text: String) {
        append_line(&self.lines, is_stderr, text);
    }

    fn snapshot_lines(&self) -> Vec<DebugOutputLine> {
        self.lines
            .lock()
            .map_or_default(|g| g.clone())
    }
}

fn append_line(lines: &Arc<Mutex<Vec<DebugOutputLine>>>, is_stderr: bool, text: String) {
    if let Ok(mut guard) = lines.lock() {
        if guard.len() >= 1_000 {
            guard.remove(0);
        }
        guard.push(DebugOutputLine { is_stderr, text });
    }
}

#[allow(clippy::too_many_lines)]
pub fn discover_run_debug_configs(
    root: &Path,
    active_file: Option<(&Path, LanguageId)>,
) -> Vec<RunDebugConfig> {
    let mut configs = Vec::new();

    if root.join("Cargo.toml").is_file() {
        configs.push(RunDebugConfig {
            name: "Rust: Cargo Run".to_owned(),
            language: "Rust",
            run_command: "cargo run".to_owned(),
            debug_command: "cargo test -- --nocapture".to_owned(),
            debugger_kind: DebuggerKind::GdbLldb,
        });
    }

    if root.join("pom.xml").is_file() {
        let mvn = if cfg!(windows) && root.join("mvnw.cmd").is_file() {
            ".\\mvnw.cmd"
        } else if root.join("mvnw").is_file() {
            "./mvnw"
        } else {
            "mvn"
        };
        configs.push(RunDebugConfig {
            name: "Java / Spring Boot".to_owned(),
            language: "Java",
            run_command: format!("{mvn} spring-boot:run"),
            debug_command: format!(
                "{mvn} spring-boot:run -Dspring-boot.run.jvmArguments=\"-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=*:5005\""
            ),
            debugger_kind: DebuggerKind::JvmJdwp,
        });
    }

    if root.join("build.gradle").is_file() || root.join("build.gradle.kts").is_file() {
        let gradle = if cfg!(windows) && root.join("gradlew.bat").is_file() {
            ".\\gradlew.bat"
        } else if root.join("gradlew").is_file() {
            "./gradlew"
        } else {
            "gradle"
        };
        configs.push(RunDebugConfig {
            name: "Gradle App".to_owned(),
            language: "Gradle",
            run_command: format!("{gradle} run"),
            debug_command: format!("{gradle} run --debug-jvm"),
            debugger_kind: DebuggerKind::JvmJdwp,
        });
    }

    if root.join("package.json").is_file() {
        configs.push(RunDebugConfig {
            name: "Node / Web Dev".to_owned(),
            language: "JS/TS",
            run_command: "npm run dev".to_owned(),
            debug_command: "node --inspect index.js".to_owned(),
            debugger_kind: DebuggerKind::NodeInspect,
        });
    }

    if root.join("go.mod").is_file() {
        configs.push(RunDebugConfig {
            name: "Go Run / Delve".to_owned(),
            language: "Go",
            run_command: "go run .".to_owned(),
            debug_command: "dlv debug".to_owned(),
            debugger_kind: DebuggerKind::Delve,
        });
    }

    if root.join("manage.py").is_file() {
        configs.push(RunDebugConfig {
            name: "Django: runserver".to_owned(),
            language: "Python / Django",
            run_command: "python manage.py runserver".to_owned(),
            debug_command: "python -m pdb manage.py runserver --noreload".to_owned(),
            debugger_kind: DebuggerKind::Pdb,
        });
    } else if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
        configs.push(RunDebugConfig {
            name: "Python: pytest".to_owned(),
            language: "Python",
            run_command: "pytest".to_owned(),
            debug_command: "python -m pytest --pdb".to_owned(),
            debugger_kind: DebuggerKind::Pdb,
        });
    }

    if root.join("pubspec.yaml").is_file() {
        configs.push(RunDebugConfig {
            name: "Flutter App".to_owned(),
            language: "Dart",
            run_command: "flutter run".to_owned(),
            debug_command: "flutter run --debug".to_owned(),
            debugger_kind: DebuggerKind::Generic,
        });
    }

    if let Some((path, lang)) = active_file {
        let rel = path.strip_prefix(root).unwrap_or(path).display().to_string();
        match lang {
            LanguageId::Python => configs.insert(
                0,
                RunDebugConfig {
                    name: format!("Python: {rel}"),
                    language: "Python",
                    run_command: format!("python \"{rel}\""),
                    debug_command: format!("python -m pdb \"{rel}\""),
                    debugger_kind: DebuggerKind::Pdb,
                },
            ),
            LanguageId::JavaScript | LanguageId::TypeScript => configs.insert(
                0,
                RunDebugConfig {
                    name: format!("Node: {rel}"),
                    language: "Node",
                    run_command: format!("node \"{rel}\""),
                    debug_command: format!("node inspect \"{rel}\""),
                    debugger_kind: DebuggerKind::NodeInspect,
                },
            ),
            LanguageId::Go => configs.insert(
                0,
                RunDebugConfig {
                    name: format!("Go: {rel}"),
                    language: "Go",
                    run_command: format!("go run \"{rel}\""),
                    debug_command: format!("dlv debug \"{rel}\""),
                    debugger_kind: DebuggerKind::Delve,
                },
            ),
            _ => {}
        }
    }

    configs
}

#[allow(clippy::too_many_lines)]
pub fn render_debug_tab(
    ui: &mut egui::Ui,
    state: &mut DebugPanelState,
    breakpoints: &[BreakpointItem],
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<DebugUiAction> {
    let mut action = None;
    let running = state.is_running();
    let kind = state
        .active_config()
        .map_or(DebuggerKind::Generic, |c| c.debugger_kind);

    ui.horizontal_wrapped(|ui| {
        if running {
            if ui.small_button("Continuar (F5)").clicked() {
                let _ = state.send_input(kind.continue_cmd());
            }
            if ui.small_button("Step Over (F10)").clicked() {
                let _ = state.send_input(kind.step_over_cmd());
            }
            if ui.small_button("Step Into (F11)").clicked() {
                let _ = state.send_input(kind.step_into_cmd());
            }
            if ui.small_button("Stack").clicked() {
                let _ = state.send_input(kind.backtrace_cmd());
            }
            if ui
                .small_button(RichText::new("Parar").small().color(to_color(palette.danger)))
                .clicked()
            {
                state.stop();
            }
        } else {
            let can_start = workspace_root.is_some() && state.active_config().is_some();
            if ds_primary_button(ui, "Iniciar Debug (F5)", can_start, false, palette).clicked()
                && let (Some(root), Some(cfg)) = (workspace_root, state.active_config().cloned())
                && let Err(err) =
                    state.start_debug(root, &cfg.debug_command, breakpoints, ui.ctx().clone())
            {
                action = Some(DebugUiAction::Notice(err));
            }
        }

        ui.separator();
        if let Some(cfg) = state.active_config() {
            ui.label(
                RichText::new(format!("Alvo: {} [{}]", cfg.name, cfg.language))
                    .small()
                    .color(to_color(palette.text_muted)),
            );
        } else {
            ui.label(
                RichText::new("Abra um projeto para detectar alvos de Run & Debug.")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
        }
        if ui.small_button("Limpar Console").clicked() {
            state.clear_output();
        }
        let dbg_lines = state.snapshot_lines();
        if !dbg_lines.is_empty()
            && ui
                .small_button(
                    RichText::new("Explicar com IA")
                        .small()
                        .color(to_color(palette.accent)),
                )
                .on_hover_text("Enviar logs do Debug para a CreatingJ IA")
                .clicked()
        {
            let tail: Vec<String> = dbg_lines
                .iter()
                .rev()
                .take(40)
                .rev()
                .map(|l| l.text.clone())
                .collect();
            action = Some(DebugUiAction::ExplainWithAi(tail.join("\n")));
        }
    });

    ui.separator();

    let total_w = ui.available_width();
    let bp_w = (total_w * 0.30).clamp(180.0, 290.0);
    let console_w = (total_w - bp_w - 14.0).max(220.0);
    let avail_h = ui.available_height().max(90.0);

    ui.horizontal_top(|ui| {
        ui.allocate_ui(egui::Vec2::new(bp_w, avail_h), |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("BREAKPOINTS ({})", breakpoints.len()))
                            .small()
                            .strong()
                            .color(to_color(palette.accent)),
                    );
                    if !breakpoints.is_empty() && ui.small_button("Limpar").clicked() {
                        action = Some(DebugUiAction::ClearAllBreakpoints);
                    }
                });
                ui.label(
                    RichText::new("F9 ou clique no gutter para marcar")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                ScrollArea::vertical()
                    .id_salt("creatingj_debug_bps")
                    .show(ui, |ui| {
                        for bp in breakpoints {
                            ui.horizontal(|ui| {
                                ds_status_dot(ui, to_color(palette.danger));
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(format!(
                                            "{}:{}",
                                            bp.display_name,
                                            bp.line + 1
                                        ))
                                        .monospace()
                                        .small(),
                                    )
                                    .clicked()
                                {
                                    action = Some(DebugUiAction::JumpToBreakpoint {
                                        path: bp.path.clone(),
                                        line: bp.line,
                                    });
                                }
                                if ui.small_button("×").clicked() {
                                    action = Some(DebugUiAction::RemoveBreakpoint {
                                        path: bp.path.clone(),
                                        line: bp.line,
                                    });
                                }
                            });
                        }
                    });
            });
        });

        ui.separator();

        ui.allocate_ui(egui::Vec2::new(console_w, avail_h), |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let resp = ui.add_enabled(
                        running,
                        TextEdit::singleline(&mut state.command_input)
                            .desired_width((console_w - 80.0).max(120.0))
                            .hint_text("Comando interativo de debug (ex.: p var, bt, n, c)..."),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.add_enabled(running, egui::Button::new("Enviar").small()).clicked()
                        || (running && enter))
                        && !state.command_input.trim().is_empty()
                    {
                        let cmd = state.command_input.trim().to_owned();
                        if let Err(err) = state.send_input(&cmd) {
                            action = Some(DebugUiAction::Notice(err));
                        } else {
                            state.command_input.clear();
                        }
                    }
                });

                Frame::new()
                    .fill(to_color(palette.bg_editor))
                    .stroke(Stroke::new(0.5, to_color(palette.border)))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        let lines = state.snapshot_lines();
                        ScrollArea::vertical()
                            .id_salt("creatingj_debug_console")
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if lines.is_empty() {
                                    ui.label(
                                        RichText::new(
                                            "Console de Debug pronto (suporta pdb, gdb/lldb, node inspect, JDWP, dlv). 0% CPU em repouso.",
                                        )
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                    );
                                }
                                for line in lines {
                                    let c = if line.is_stderr {
                                        to_color(palette.danger)
                                    } else {
                                        to_color(palette.text_primary)
                                    };
                                    ui.label(RichText::new(line.text).monospace().small().color(c));
                                }
                            });
                    });
            });
        });
    });

    action
}
