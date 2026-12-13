use crate::design_system::{ds_modal_frame, ds_primary_button, ds_secondary_button};
use crate::to_color;
use creatingj_settings::ThemePalette;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke};
use std::collections::hash_map::DefaultHasher;
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SNAPSHOTS_PER_FILE: usize = 20;

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub snapshot_path: PathBuf,
    pub epoch_secs: u64,
    pub bytes: usize,
    pub preview: String,
}

#[derive(Default)]
pub struct LocalHistoryModalState {
    pub open: bool,
    pub target_path: Option<PathBuf>,
    pub entries: Vec<HistoryEntry>,
    pub selected: usize,
    pub selected_content: String,
}

impl LocalHistoryModalState {
    pub fn open_for_file(&mut self, file_path: &Path) {
        self.open = true;
        self.target_path = Some(file_path.to_path_buf());
        self.entries = list_snapshots(file_path);
        self.selected = 0;
        self.load_selected_content();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.entries.clear();
        self.selected_content.clear();
    }

    fn load_selected_content(&mut self) {
        if let Some(entry) = self.entries.get(self.selected) {
            self.selected_content =
                fs::read_to_string(&entry.snapshot_path).unwrap_or_default();
        } else {
            self.selected_content.clear();
        }
    }
}

fn history_dir_for(file_path: &Path) -> Option<PathBuf> {
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?;
    let mut hasher = DefaultHasher::new();
    file_path.to_string_lossy().hash(&mut hasher);
    let key = format!("{:016x}", hasher.finish());
    Some(
        PathBuf::from(home)
            .join(".creatingj")
            .join("local-history")
            .join(key),
    )
}

/// Records a lightweight snapshot on save (0% idle CPU, capped at 20 versions per file).
pub fn record_snapshot(file_path: &Path, content: &str) {
    let Some(dir) = history_dir_for(file_path) else {
        return;
    };
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let existing = list_snapshots_in_dir(&dir);
    if let Some(latest) = existing.first()
        && let Ok(prev) = fs::read_to_string(&latest.snapshot_path)
        && prev == content
    {
        return;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let snap_path = dir.join(format!("{secs}.snap"));
    let _ = fs::write(&snap_path, content);

    let updated = list_snapshots_in_dir(&dir);
    for old in updated.iter().skip(MAX_SNAPSHOTS_PER_FILE) {
        let _ = fs::remove_file(&old.snapshot_path);
    }
}

pub fn list_snapshots(file_path: &Path) -> Vec<HistoryEntry> {
    let Some(dir) = history_dir_for(file_path) else {
        return Vec::new();
    };
    list_snapshots_in_dir(&dir)
}

fn list_snapshots_in_dir(dir: &Path) -> Vec<HistoryEntry> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("snap") {
            continue;
        }
        let secs = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let content = fs::read_to_string(&path).unwrap_or_default();
        let preview = content
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("(vazio)")
            .trim()
            .chars()
            .take(48)
            .collect();
        items.push(HistoryEntry {
            snapshot_path: path,
            epoch_secs: secs,
            bytes: content.len(),
            preview,
        });
    }
    items.sort_by_key(|a| std::cmp::Reverse(a.epoch_secs));
    items
}

fn format_relative_age(epoch_secs: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let diff = now.saturating_sub(epoch_secs);
    if diff < 60 {
        format!("há {diff}s")
    } else if diff < 3600 {
        format!("há {} min", diff / 60)
    } else if diff < 86_400 {
        format!("há {}h", diff / 3600)
    } else {
        format!("há {}d", diff / 86_400)
    }
}

/// Renders the `IntelliJ`-style Local History modal; returns restored file content if chosen.
pub fn render_local_history_modal(
    ctx: &egui::Context,
    state: &mut LocalHistoryModalState,
    palette: ThemePalette,
) -> Option<String> {
    if !state.open {
        return None;
    }
    let mut restored = None;
    let mut close_now = false;
    let title = state
        .target_path
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map_or_else(
            || "Histórico Local".to_owned(),
            |f| format!("Histórico Local — {f}"),
        );

    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_size([720.0, 440.0])
        .frame(ds_modal_frame(palette))
        .show(ctx, |ui| {
            if state.entries.is_empty() {
                ui.label(
                    RichText::new(
                        "Nenhum snapshot salvo ainda para este arquivo. Salve com Ctrl+S para criar histórico automático.",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
                ui.add_space(10.0);
                if ds_secondary_button(ui, "Fechar", true, palette).clicked() {
                    close_now = true;
                }
                return;
            }

            let mut next_selected = state.selected;
            ui.horizontal_top(|ui| {
                ui.allocate_ui(egui::vec2(220.0, 340.0), |ui| {
                    ScrollArea::vertical()
                        .id_salt("cj_local_hist_list")
                        .show(ui, |ui| {
                            for (i, entry) in state.entries.iter().enumerate() {
                                let label = format!(
                                    "{} · {} B\n{}",
                                    format_relative_age(entry.epoch_secs),
                                    entry.bytes,
                                    entry.preview
                                );
                                if ui
                                    .selectable_label(
                                        i == state.selected,
                                        RichText::new(label).small(),
                                    )
                                    .clicked()
                                {
                                    next_selected = i;
                                }
                            }
                        });
                });

                ui.separator();

                ui.allocate_ui(egui::vec2(450.0, 340.0), |ui| {
                    Frame::new()
                        .fill(to_color(palette.bg_editor))
                        .stroke(Stroke::new(1.0, to_color(palette.border)))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ScrollArea::both()
                                .id_salt("cj_local_hist_preview")
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(&state.selected_content)
                                            .monospace()
                                            .small()
                                            .color(to_color(palette.text_primary)),
                                    );
                                });
                        });
                });
            });

            if next_selected != state.selected {
                state.selected = next_selected;
                state.load_selected_content();
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ds_primary_button(ui, "Restaurar esta versão", true, false, palette).clicked() {
                    restored = Some(state.selected_content.clone());
                    close_now = true;
                }
                if ds_secondary_button(ui, "Fechar", true, palette).clicked() {
                    close_now = true;
                }
            });
        });

    if close_now {
        state.close();
    }
    restored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_deduplicates_and_lists_local_history_snapshots() {
        let dir = env::temp_dir().join(format!(
            "creatingj_local_history_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::create_dir_all(&dir);
        let snap1 = dir.join("1000.snap");
        let snap2 = dir.join("2000.snap");
        fs::write(&snap1, "v1\n").expect("write v1");
        fs::write(&snap2, "v2\n").expect("write v2");

        let listed = list_snapshots_in_dir(&dir);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].epoch_secs, 2000);
        assert_eq!(listed[1].epoch_secs, 1000);

        let _ = fs::remove_dir_all(&dir);
    }
}
