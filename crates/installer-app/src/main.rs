#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Margin, ProgressBar, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions,
    Vec2, vec2,
};
use std::env;
use std::fs;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const INSTALLER_LOGO_PNG: &[u8] = include_bytes!("../../../assets/creatingj-installer.png");
const IDE_ICO_BYTES: &[u8] = include_bytes!("../../../assets/creatingj-ide.ico");

#[cfg(feature = "embedded-payload")]
const EMBEDDED_STUDIO_EXE: &[u8] =
    include_bytes!("../../../target/release/creatingj-studio.exe");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardStep {
    Welcome,
    Running,
    Done,
    Failed,
}

enum InstallProgress {
    Step { progress: f32, message: String },
    Finished { summary: String, uninstalled: bool },
    Error(String),
}

#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
struct InstallOptions {
    install_dir: PathBuf,
    create_shortcuts: bool,
    add_to_path: bool,
    register_context_menu: bool,
}

#[allow(clippy::struct_excessive_bools)]
struct InstallerApp {
    step: WizardStep,
    install_dir_input: String,
    create_shortcuts: bool,
    add_to_path: bool,
    register_context_menu: bool,
    launch_after_finish: bool,
    already_installed: bool,
    uninstalled_mode: bool,
    progress: f32,
    logs: Vec<String>,
    final_message: String,
    rx: Option<Receiver<InstallProgress>>,
    logo_texture: Option<TextureHandle>,
    styled: bool,
}

impl InstallerApp {
    fn new() -> Self {
        let default_dir = default_install_dir();
        let already_installed = default_dir.join("creatingj-studio.exe").is_file();
        Self {
            step: WizardStep::Welcome,
            install_dir_input: default_dir.display().to_string(),
            create_shortcuts: true,
            add_to_path: true,
            register_context_menu: true,
            launch_after_finish: true,
            already_installed,
            uninstalled_mode: false,
            progress: 0.0,
            logs: Vec::new(),
            final_message: String::new(),
            rx: None,
            logo_texture: None,
            styled: false,
        }
    }

    fn ensure_style(&mut self, ctx: &egui::Context) {
        if self.styled {
            return;
        }
        install_ui_font(ctx);
        let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
        let mut v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(25, 26, 29);
        v.window_fill = Color32::from_rgb(25, 26, 29);
        v.extreme_bg_color = Color32::from_rgb(18, 19, 22);
        v.widgets.inactive.bg_fill = Color32::from_rgb(38, 40, 46);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(38, 40, 46);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(56, 60, 70));
        v.widgets.inactive.corner_radius = CornerRadius::same(6);
        v.widgets.hovered.bg_fill = Color32::from_rgb(48, 51, 59);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(48, 51, 59);
        v.widgets.hovered.corner_radius = CornerRadius::same(6);
        v.selection.bg_fill = Color32::from_rgb(56, 113, 225);
        style.visuals = v;
        style.spacing.item_spacing = vec2(8.0, 6.0);
        ctx.set_style_of(egui::Theme::Dark, style);
        ctx.set_theme(egui::Theme::Dark);
        self.styled = true;
    }

    fn ensure_logo(&mut self, ctx: &egui::Context) {
        if self.logo_texture.is_some() {
            return;
        }
        if let Ok(img) =
            image::load_from_memory_with_format(INSTALLER_LOGO_PNG, image::ImageFormat::Png)
        {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let color_img =
                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba.into_raw());
            self.logo_texture =
                Some(ctx.load_texture("cj_installer_logo", color_img, TextureOptions::LINEAR));
        }
    }

    fn start_install(&mut self, ctx: egui::Context) {
        let opts = InstallOptions {
            install_dir: PathBuf::from(self.install_dir_input.trim()),
            create_shortcuts: self.create_shortcuts,
            add_to_path: self.add_to_path,
            register_context_menu: self.register_context_menu,
        };
        self.step = WizardStep::Running;
        self.progress = 0.05;
        self.logs.clear();
        self.logs
            .push("Iniciando instalação do CreatingJ Studio...".to_owned());

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = run_install_pipeline(&opts, &tx, &ctx);
            match res {
                Ok(summary) => {
                    let _ = tx.send(InstallProgress::Finished {
                        summary,
                        uninstalled: false,
                    });
                }
                Err(err) => {
                    let _ = tx.send(InstallProgress::Error(err));
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_uninstall(&mut self, ctx: egui::Context) {
        let dir = PathBuf::from(self.install_dir_input.trim());
        self.step = WizardStep::Running;
        self.progress = 0.1;
        self.logs.clear();
        self.logs
            .push("Removendo CreatingJ Studio do sistema...".to_owned());

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let summary = run_uninstall_pipeline(&dir, &tx, &ctx);
            let _ = tx.send(InstallProgress::Finished {
                summary,
                uninstalled: true,
            });
            ctx.request_repaint();
        });
    }

    fn poll_worker(&mut self) {
        let mut drained = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                drained.push(ev);
            }
        }
        for ev in drained {
            match ev {
                InstallProgress::Step { progress, message } => {
                    self.progress = progress;
                    self.logs.push(message);
                }
                InstallProgress::Finished {
                    summary,
                    uninstalled,
                } => {
                    self.progress = 1.0;
                    self.final_message = summary;
                    self.uninstalled_mode = uninstalled;
                    self.already_installed = !uninstalled;
                    self.step = WizardStep::Done;
                    self.rx = None;
                }
                InstallProgress::Error(err) => {
                    self.final_message = err;
                    self.step = WizardStep::Failed;
                    self.rx = None;
                }
            }
        }
    }
}

impl eframe::App for InstallerApp {
    #[allow(clippy::too_many_lines)]
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.ensure_style(&ctx);
        self.ensure_logo(&ctx);
        self.poll_worker();

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(25, 26, 29))
                    .inner_margin(Margin::same(22)),
            )
            .show(ui, |ui| {
                // Header banner with official Installer Logo
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.image((tex.id(), Vec2::splat(72.0)));
                    }
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("CreatingJ Studio")
                                .font(FontId::proportional(21.0))
                                .strong()
                                .color(Color32::from_rgb(232, 236, 244)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Instalador Oficial v{} — Não existe limite para sua imaginação.",
                                env!("CARGO_PKG_VERSION")
                            ))
                            .font(FontId::proportional(12.0))
                            .color(Color32::from_rgb(148, 154, 166)),
                        );
                    });
                });

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(12.0);

                match self.step {
                    WizardStep::Welcome => {
                        ui.label(
                            RichText::new("Pasta de instalação")
                                .strong()
                                .color(Color32::from_rgb(220, 224, 232)),
                        );
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.install_dir_input)
                                    .desired_width((ui.available_width() - 96.0).max(200.0)),
                            );
                            if ui.button("Alterar...").clicked()
                                && let Some(folder) = rfd::FileDialog::new()
                                    .set_title("Escolher pasta de instalação — CreatingJ Studio")
                                    .pick_folder()
                            {
                                let final_dir = normalize_install_dir(&folder);
                                self.install_dir_input = final_dir.display().to_string();
                                self.already_installed =
                                    final_dir.join("creatingj-studio.exe").is_file();
                            }
                        });

                        ui.add_space(12.0);
                        Frame::new()
                            .fill(Color32::from_rgb(33, 35, 40))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(51, 54, 62)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("Opções de integração")
                                        .strong()
                                        .small()
                                        .color(Color32::from_rgb(156, 162, 174)),
                                );
                                ui.add_space(4.0);
                                ui.checkbox(
                                    &mut self.create_shortcuts,
                                    "Criar atalhos no Menu Iniciar e Área de Trabalho",
                                );
                                ui.checkbox(
                                    &mut self.add_to_path,
                                    "Adicionar comando curto 'cj' e 'creatingj-studio' no PATH",
                                );
                                ui.checkbox(
                                    &mut self.register_context_menu,
                                    "Adicionar \"Abrir com CreatingJ Studio\" no menu do Windows Explorer",
                                );
                            });

                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            let cta = if self.already_installed {
                                "Atualizar / Reinstalar"
                            } else {
                                "Instalar Agora"
                            };
                            if primary_button(ui, cta, 165.0).clicked() {
                                self.start_install(ctx.clone());
                            }
                            if self.already_installed && ui.button("Desinstalar").clicked() {
                                self.start_uninstall(ctx.clone());
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Cancelar").clicked() {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                },
                            );
                        });
                    }
                    WizardStep::Running => {
                        let content_w = ui.available_width().max(260.0);
                        ui.label(
                            RichText::new("Preparando CreatingJ Studio...")
                                .strong()
                                .color(Color32::from_rgb(228, 232, 240)),
                        );
                        ui.add_space(8.0);
                        ui.add(
                            ProgressBar::new(self.progress)
                                .desired_width(content_w)
                                .show_percentage(),
                        );
                        ui.add_space(10.0);
                        Frame::new()
                            .fill(Color32::from_rgb(18, 19, 22))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(48, 51, 58)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width((content_w - 22.0).max(220.0));
                                egui::ScrollArea::vertical()
                                    .id_salt("cj_setup_logs")
                                    .max_height(145.0)
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        for line in &self.logs {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(line)
                                                        .small()
                                                        .monospace()
                                                        .color(Color32::from_rgb(172, 178, 190)),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                            });
                    }
                    WizardStep::Done => {
                        Frame::new()
                            .fill(Color32::from_rgb(27, 46, 36))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(78, 157, 108)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(if self.uninstalled_mode {
                                        "Desinstalação concluída!"
                                    } else {
                                        "CreatingJ Studio instalado com sucesso!"
                                    })
                                    .strong()
                                    .color(Color32::from_rgb(122, 214, 154)),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(&self.final_message)
                                        .small()
                                        .color(Color32::from_rgb(220, 226, 234)),
                                );
                            });

                        if !self.uninstalled_mode {
                            ui.add_space(12.0);
                            ui.checkbox(
                                &mut self.launch_after_finish,
                                "Abrir CreatingJ Studio agora",
                            );
                        }

                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, "Concluir", 130.0).clicked() {
                                if !self.uninstalled_mode && self.launch_after_finish {
                                    let exe = PathBuf::from(self.install_dir_input.trim())
                                        .join("creatingj-studio.exe");
                                    let _ = Command::new(exe).spawn();
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                    WizardStep::Failed => {
                        Frame::new()
                            .fill(Color32::from_rgb(54, 27, 30))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(228, 101, 110)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("Não foi possível concluir a instalação")
                                        .strong()
                                        .color(Color32::from_rgb(245, 134, 142)),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(&self.final_message)
                                        .small()
                                        .color(Color32::from_rgb(226, 228, 234)),
                                );
                            });
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, "Tentar Novamente", 150.0).clicked() {
                                self.step = WizardStep::Welcome;
                            }
                            if ui.button("Fechar").clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                }
            });
    }
}

fn primary_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if resp.is_pointer_button_down_on() {
            Color32::from_rgb(47, 94, 185)
        } else if resp.hovered() {
            Color32::from_rgb(83, 138, 249)
        } else {
            Color32::from_rgb(56, 113, 225)
        };
        p.rect_filled(rect, CornerRadius::same(7), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(1.0, Color32::from_rgb(113, 161, 254).linear_multiply(0.35)),
            StrokeKind::Inside,
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(12.8, FontFamily::Proportional),
            Color32::WHITE,
        );
    }
    resp
}

fn install_ui_font(ctx: &egui::Context) {
    let path = Path::new(r"C:\Windows\Fonts\segoeui.ttf");
    if let Ok(bytes) = fs::read(path)
        && !bytes.is_empty()
    {
        let mut fonts = FontDefinitions::default();
        fonts
            .font_data
            .insert("segoe".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "segoe".to_owned());
        }
        ctx.set_fonts(fonts);
    }
}

fn default_install_dir() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .or_else(|| env::var_os("HOME"))
        .map_or_else(
            || PathBuf::from(r"C:\CreatingJ Studio"),
            |base| PathBuf::from(base).join("CreatingJ Studio"),
        )
}

/// Ensures installation never writes directly into a drive root (e.g. `D:\` -> `D:\CreatingJ Studio`).
fn normalize_install_dir(selected: &Path) -> PathBuf {
    let is_creatingj_dir = selected
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("CreatingJ Studio") || n.eq_ignore_ascii_case("CreatingJStudio"));
    if is_creatingj_dir {
        selected.to_path_buf()
    } else {
        selected.join("CreatingJ Studio")
    }
}

fn hidden_cmd(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn send_step(
    tx: &mpsc::Sender<InstallProgress>,
    ctx: &egui::Context,
    progress: f32,
    msg: impl Into<String>,
) {
    let _ = tx.send(InstallProgress::Step {
        progress,
        message: msg.into(),
    });
    ctx.request_repaint();
}

#[allow(clippy::too_many_lines)]
fn run_install_pipeline(
    opts: &InstallOptions,
    tx: &mpsc::Sender<InstallProgress>,
    ctx: &egui::Context,
) -> Result<String, String> {
    if opts.install_dir.as_os_str().is_empty() {
        return Err("Informe uma pasta de instalação válida.".to_owned());
    }
    let install_dir = if opts.install_dir.parent().is_none() {
        opts.install_dir.join("CreatingJ Studio")
    } else {
        opts.install_dir.clone()
    };

    send_step(tx, ctx, 0.15, "Encerrando instâncias abertas do CreatingJ Studio...");
    #[cfg(target_os = "windows")]
    {
        let _ = hidden_cmd("taskkill")
            .args(["/F", "/IM", "creatingj-studio.exe"])
            .output();
    }

    send_step(
        tx,
        ctx,
        0.30,
        format!("Criando diretório {}...", install_dir.display()),
    );
    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Falha ao criar pasta de instalação: {e}"))?;

    let target_exe = install_dir.join("creatingj-studio.exe");
    let target_ico = install_dir.join("creatingj-ide.ico");

    send_step(tx, ctx, 0.50, "Instalando executável e ícones oficiais...");
    write_studio_binary(&target_exe)?;
    fs::write(&target_ico, IDE_ICO_BYTES)
        .map_err(|e| format!("Falha ao gravar ícone oficial: {e}"))?;

    let cj_cmd = install_dir.join("cj.cmd");
    let cj_script = "@echo off\r\nsetlocal\r\nif \"%~1\"==\"\" (\r\n    start \"\" \"%~dp0creatingj-studio.exe\"\r\n) else (\r\n    start \"\" \"%~dp0creatingj-studio.exe\" %*\r\n)\r\n";
    fs::write(&cj_cmd, cj_script).map_err(|e| format!("Falha ao criar comando cj.cmd: {e}"))?;

    // Default user settings pointing to CreatingJ backend (if not yet created)
    if let Some(home) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        let cfg_dir = PathBuf::from(home).join(".creatingj");
        let cfg_file = cfg_dir.join("studio-settings.json");
        if !cfg_file.exists() {
            let _ = fs::create_dir_all(&cfg_dir);
            let default_json = r#"{
  "theme": "dark",
  "layout_mode": "editor",
  "show_sidebar": true,
  "show_bottom_panel": true,
  "show_ai_panel": true,
  "editor": {
    "font_size": 13.5,
    "tab_size": 4,
    "insert_spaces": true,
    "show_line_numbers": true,
    "low_power_reactive": true,
    "wrap_guide_column": 100,
    "show_minimap": true,
    "show_inline_blame": true,
    "sticky_scroll": true,
    "auto_close_pairs": true,
    "format_on_save": false
  },
  "platform": {
    "api_base_url": "https://api-creatingj.jgnx.com.br",
    "web_app_url": "https://creatingj.jgnx.com.br",
    "max_context_bytes": 32768
  },
  "recent_workspaces": []
}"#;
            let _ = fs::write(&cfg_file, default_json);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if opts.add_to_path {
            send_step(tx, ctx, 0.70, "Registrando 'cj' e 'creatingj-studio' no PATH...");
            run_ps_integration_add_path(&install_dir)?;
        }
        if opts.create_shortcuts {
            send_step(tx, ctx, 0.85, "Criando atalhos no Menu Iniciar e Área de Trabalho...");
            run_ps_create_shortcuts(&target_exe, &target_ico)?;
        }
        if opts.register_context_menu {
            send_step(
                tx,
                ctx,
                0.95,
                "Registrando 'Abrir com CreatingJ Studio' no Windows Explorer...",
            );
            run_reg_context_menu(&target_exe, &target_ico)?;
        }
    }

    Ok(format!(
        "Instalado em {}.\nUse 'cj .' ou 'creatingj-studio .' no terminal ou clique com o botão direito em qualquer pasta.",
        install_dir.display()
    ))
}

fn write_studio_binary(target_exe: &Path) -> Result<(), String> {
    #[cfg(feature = "embedded-payload")]
    {
        fs::write(target_exe, EMBEDDED_STUDIO_EXE)
            .map_err(|e| format!("Falha ao extrair creatingj-studio.exe: {e}"))?;
        Ok(())
    }

    #[cfg(not(feature = "embedded-payload"))]
    {
        let mut candidates = Vec::new();
        if let Ok(self_exe) = env::current_exe()
            && let Some(parent) = self_exe.parent()
        {
            candidates.push(parent.join("creatingj-studio.exe"));
        }
        if let Some(home) = env::var_os("USERPROFILE") {
            candidates.push(PathBuf::from(home).join(".cargo").join("bin").join("creatingj-studio.exe"));
        }
        for cand in candidates {
            if cand.is_file() {
                fs::copy(&cand, target_exe)
                    .map_err(|e| format!("Falha ao copiar {}: {e}", cand.display()))?;
                return Ok(());
            }
        }
        Err("Binário creatingj-studio.exe não encontrado ao lado do instalador.".to_owned())
    }
}

fn run_uninstall_pipeline(
    install_dir: &Path,
    tx: &mpsc::Sender<InstallProgress>,
    ctx: &egui::Context,
) -> String {
    send_step(tx, ctx, 0.30, "Encerrando CreatingJ Studio...");
    #[cfg(target_os = "windows")]
    {
        let _ = hidden_cmd("taskkill")
            .args(["/F", "/IM", "creatingj-studio.exe"])
            .output();
        send_step(tx, ctx, 0.60, "Removendo atalhos, PATH e menu de contexto...");
        for key in [
            r"HKCU\Software\Classes\Directory\shell\CreatingJStudio",
            r"HKCU\Software\Classes\Directory\Background\shell\CreatingJStudio",
            r"HKCU\Software\Classes\*\shell\CreatingJStudio",
        ] {
            let _ = hidden_cmd("reg").args(["delete", key, "/f"]).output();
        }
        let escaped = install_dir.display().to_string().replace('\'', "''");
        let ps = format!(
            "$ErrorActionPreference='SilentlyContinue'; \
             Remove-Item (Join-Path $env:APPDATA 'Microsoft\\Windows\\Start Menu\\Programs\\CreatingJ Studio.lnk') -Force; \
             Remove-Item (Join-Path ([Environment]::GetFolderPath('Desktop')) 'CreatingJ Studio.lnk') -Force; \
             $p=[Environment]::GetEnvironmentVariable('Path','User'); \
             if($p){{ $f=($p -split ';' | Where-Object {{ $_ -and ($_ -ne '{escaped}') }}) -join ';'; [Environment]::SetEnvironmentVariable('Path',$f,'User') }}"
        );
        let _ = hidden_cmd("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
            .output();
    }
    send_step(tx, ctx, 0.85, "Removendo arquivos da pasta de instalação...");
    // Safety: NEVER delete a drive root!
    if install_dir.parent().is_some() && install_dir.exists() {
        let _ = fs::remove_dir_all(install_dir);
    } else if install_dir.exists() {
        for f in ["creatingj-studio.exe", "creatingj-ide.ico", "cj.cmd"] {
            let _ = fs::remove_file(install_dir.join(f));
        }
    }
    "CreatingJ Studio foi removido com segurança.".to_owned()
}

#[cfg(target_os = "windows")]
fn run_ps_integration_add_path(install_dir: &Path) -> Result<(), String> {
    let dir = install_dir.display().to_string().replace('\'', "''");
    let script = format!(
        "$p=[Environment]::GetEnvironmentVariable('Path','User'); if(-not $p){{$p=''}}; \
         $parts=$p -split ';' | Where-Object {{ $_ -and ($_ -ne '{dir}') }}; \
         [Environment]::SetEnvironmentVariable('Path', (($parts + '{dir}') -join ';'), 'User')"
    );
    run_ps(&script)
}

#[cfg(target_os = "windows")]
fn run_ps_create_shortcuts(exe: &Path, ico: &Path) -> Result<(), String> {
    let exe_s = exe.display().to_string().replace('\'', "''");
    let ico_s = ico.display().to_string().replace('\'', "''");
    let script = format!(
        "$ws=New-Object -ComObject WScript.Shell; \
         $targets=@((Join-Path $env:APPDATA 'Microsoft\\Windows\\Start Menu\\Programs\\CreatingJ Studio.lnk'), (Join-Path ([Environment]::GetFolderPath('Desktop')) 'CreatingJ Studio.lnk')); \
         foreach($t in $targets){{ $s=$ws.CreateShortcut($t); $s.TargetPath='{exe_s}'; $s.IconLocation='{ico_s},0'; $s.Description='CreatingJ Studio'; $s.Save() }}"
    );
    run_ps(&script)
}

#[cfg(target_os = "windows")]
fn run_reg_context_menu(exe: &Path, ico: &Path) -> Result<(), String> {
    let exe_s = exe.display().to_string();
    let ico_s = format!("{},0", ico.display());
    let entries = [
        (
            r"HKCU\Software\Classes\Directory\shell\CreatingJStudio",
            format!("\"{exe_s}\" \"%1\""),
        ),
        (
            r"HKCU\Software\Classes\Directory\Background\shell\CreatingJStudio",
            format!("\"{exe_s}\" \"%V\""),
        ),
        (
            r"HKCU\Software\Classes\*\shell\CreatingJStudio",
            format!("\"{exe_s}\" \"%1\""),
        ),
    ];
    for (key, cmd_val) in entries {
        run_reg(&["add", key, "/ve", "/d", "Abrir com CreatingJ Studio", "/f"])?;
        run_reg(&["add", key, "/v", "Icon", "/d", &ico_s, "/f"])?;
        let cmd_key = format!(r"{key}\command");
        run_reg(&["add", &cmd_key, "/ve", "/d", &cmd_val, "/f"])?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn run_reg(args: &[&str]) -> Result<(), String> {
    let out = hidden_cmd("reg")
        .args(args)
        .output()
        .map_err(|e| format!("Falha ao atualizar registro do Windows: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

#[cfg(target_os = "windows")]
fn run_ps(script: &str) -> Result<(), String> {
    let out = hidden_cmd("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .output()
        .map_err(|e| format!("Falha ao executar integração Windows: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

fn build_installer_window_icon() -> Option<egui::IconData> {
    let img =
        image::load_from_memory_with_format(INSTALLER_LOGO_PNG, image::ImageFormat::Png).ok()?;
    let small = img.resize_exact(64, 64, image::imageops::FilterType::Triangle);
    let rgba = small.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn main() -> ExitCode {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Instalar CreatingJ Studio")
        .with_inner_size([560.0, 385.0])
        .with_resizable(false);
    if let Some(icon) = build_installer_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        multisampling: 0,
        ..Default::default()
    };

    match eframe::run_native(
        "Instalar CreatingJ Studio",
        options,
        Box::new(|_cc| Ok(Box::new(InstallerApp::new()))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Erro ao iniciar instalador CreatingJ Studio: {err}");
            ExitCode::FAILURE
        }
    }
}
