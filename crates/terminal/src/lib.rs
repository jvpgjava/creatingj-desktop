use creatingj_workspace::safe_resolve;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use thiserror::Error;

const MAX_OUTPUT_LINES: usize = 1_000;
const MAX_LINE_CHARS: usize = 512;

#[derive(Debug, Error)]
pub enum TerminalError {
    #[error("Erro de I/O no terminal: {0}")]
    Io(#[from] std::io::Error),
    #[error("Diretório de trabalho fora do workspace: {0}")]
    InvalidCwd(String),
    #[error("Comando vazio.")]
    EmptyCommand,
    #[error("Já existe um comando em execução nesta sessão de terminal.")]
    Busy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalOrigin {
    UserManual,
    AgentApproved,
}

impl TerminalOrigin {
    pub fn badge(self) -> &'static str {
        match self {
            Self::UserManual => "MANUAL",
            Self::AgentApproved => "AGENTE APROVADO",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLine {
    pub origin: TerminalOrigin,
    pub is_stderr: bool,
    pub text: String,
}

pub struct TerminalSession {
    lines: Arc<Mutex<VecDeque<TerminalLine>>>,
    running: Arc<AtomicBool>,
    active_child: Arc<Mutex<Option<Child>>>,
}

impl Default for TerminalSession {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalSession {
    pub fn new() -> Self {
        Self {
            lines: Arc::new(Mutex::new(VecDeque::with_capacity(256))),
            running: Arc::new(AtomicBool::new(false)),
            active_child: Arc::new(Mutex::new(None)),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn lines_snapshot(&self) -> Vec<TerminalLine> {
        self.lines
            .lock()
            .map_or_default(|q| q.iter().cloned().collect())
    }

    pub fn clear(&self) {
        if let Ok(mut q) = self.lines.lock() {
            q.clear();
        }
    }

    pub fn run_command<F>(
        &self,
        workspace_root: &Path,
        cwd: &Path,
        command_line: &str,
        origin: TerminalOrigin,
        on_update: F,
    ) -> Result<(), TerminalError>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let trimmed = command_line.trim();
        if trimmed.is_empty() {
            return Err(TerminalError::EmptyCommand);
        }
        let resolved_cwd = safe_resolve(workspace_root, cwd)
            .map_err(|_| TerminalError::InvalidCwd(cwd.display().to_string()))?;
        if !resolved_cwd.is_dir() {
            return Err(TerminalError::InvalidCwd(
                resolved_cwd.display().to_string(),
            ));
        }

        if self.running.swap(true, Ordering::SeqCst) {
            return Err(TerminalError::Busy);
        }

        push_line(
            &self.lines,
            TerminalLine {
                origin,
                is_stderr: false,
                text: format!("[{}] $ {trimmed}", origin.badge()),
            },
        );

        let mut cmd = build_shell_command(trimmed);
        cmd.current_dir(&resolved_cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                self.running.store(false, Ordering::SeqCst);
                return Err(TerminalError::Io(err));
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        if let Ok(mut slot) = self.active_child.lock() {
            *slot = Some(child);
        }

        let notify = Arc::new(on_update);
        notify();

        let out_handle = spawn_stream_reader(
            stdout,
            origin,
            false,
            Arc::clone(&self.lines),
            Arc::clone(&notify),
        );
        let err_handle = spawn_stream_reader(
            stderr,
            origin,
            true,
            Arc::clone(&self.lines),
            Arc::clone(&notify),
        );

        let lines_done = Arc::clone(&self.lines);
        let running_done = Arc::clone(&self.running);
        let child_slot = Arc::clone(&self.active_child);
        let notify_done = Arc::clone(&notify);

        thread::spawn(move || {
            let _ = out_handle.join();
            let _ = err_handle.join();
            let exit_msg = if let Ok(mut slot) = child_slot.lock()
                && let Some(mut child) = slot.take()
            {
                match child.wait() {
                    Ok(status) => {
                        format!(
                            "[processo encerrado com código {}]",
                            status.code().unwrap_or(-1)
                        )
                    }
                    Err(err) => format!("[erro ao aguardar processo: {err}]"),
                }
            } else {
                "[processo cancelado]".to_owned()
            };
            push_line(
                &lines_done,
                TerminalLine {
                    origin,
                    is_stderr: false,
                    text: exit_msg,
                },
            );
            running_done.store(false, Ordering::SeqCst);
            notify_done();
        });

        Ok(())
    }

    pub fn cancel(&self) {
        if let Ok(mut slot) = self.active_child.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.running.store(false, Ordering::SeqCst);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn spawn_stream_reader<R, F>(
    stream: Option<R>,
    origin: TerminalOrigin,
    is_stderr: bool,
    lines: Arc<Mutex<VecDeque<TerminalLine>>>,
    notify: Arc<F>,
) -> thread::JoinHandle<()>
where
    R: std::io::Read + Send + 'static,
    F: Fn() + Send + Sync + 'static,
{
    thread::spawn(move || {
        if let Some(reader_src) = stream {
            let reader = BufReader::new(reader_src);
            for line in reader.lines().map_while(Result::ok) {
                push_line(
                    &lines,
                    TerminalLine {
                        origin,
                        is_stderr,
                        text: truncate_line(&line),
                    },
                );
                notify();
            }
        }
    })
}

fn build_shell_command(command_line: &str) -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command_line]).creation_flags(0x0800_0000);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command_line]);
        cmd
    }
}

fn push_line(buf: &Mutex<VecDeque<TerminalLine>>, line: TerminalLine) {
    if let Ok(mut q) = buf.lock() {
        if q.len() >= MAX_OUTPUT_LINES {
            q.pop_front();
        }
        q.push_back(line);
    }
}

fn truncate_line(raw: &str) -> String {
    if raw.chars().count() <= MAX_LINE_CHARS {
        raw.to_owned()
    } else {
        let mut out: String = raw.chars().take(MAX_LINE_CHARS).collect();
        out.push_str(" ...");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    #[test]
    fn executes_manual_command_in_workspace_and_rejects_outside_cwd() {
        let root = std::env::temp_dir().join(format!("creatingj-term-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("mkdir");

        let term = TerminalSession::new();
        assert!(
            term.run_command(
                &root,
                Path::new("../outside"),
                "echo nope",
                TerminalOrigin::UserManual,
                || {}
            )
            .is_err()
        );

        term.run_command(
            &root,
            &root,
            "echo creatingj-terminal-ok",
            TerminalOrigin::UserManual,
            || {},
        )
        .expect("spawn ok");

        let deadline = Instant::now() + Duration::from_secs(5);
        while term.is_running() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!term.is_running());

        let snapshot = term.lines_snapshot();
        assert!(
            snapshot
                .iter()
                .any(|l| l.text.contains("creatingj-terminal-ok")
                    && l.origin == TerminalOrigin::UserManual)
        );
        let _ = fs::remove_dir_all(&root);
    }
}
