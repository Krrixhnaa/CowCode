use crate::editor::{DiagnosticItem, DiagnosticSeverity, TextBuffer};
use crate::icons::{FONT_CODICON, codicon};
use crate::theme::{VsTheme, paint_tactile_icon_bg, tactile_button_state};
use crate::workbench::cpp::CppEngine;
use crate::workbench::terminal::TerminalManager;
use egui::{
    Align2, CornerRadius, FontFamily, FontId, Pos2, RichText, ScrollArea, Sense, Stroke, Ui, vec2,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Problems,
    Output,
    DebugConsole,
    Terminal,
}

pub enum PanelAction {
    None,
    JumpToDiagnostic {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    ClosePanel,
    ToggleMaximize,
    RequestCppCheck,
}

pub struct BottomPanelState {
    pub active_tab: BottomTab,
    pub maximized: bool,
    pub diagnostics: Vec<DiagnosticItem>,
    pub output_lines: Vec<String>,
    pub debug_lines: Vec<String>,
    pub checking_cargo: bool,
    cargo_rx: Option<Receiver<(Vec<DiagnosticItem>, Vec<String>)>>,
}

impl Default for BottomPanelState {
    fn default() -> Self {
        Self {
            active_tab: BottomTab::Terminal,
            maximized: false,
            diagnostics: Vec::new(),
            output_lines: vec!["CowCode Studio initialized.".to_string()],
            debug_lines: vec![
                "Debug Console ready. Press F5 to run the active file or project.".to_string(),
            ],
            checking_cargo: false,
            cargo_rx: None,
        }
    }
}

impl BottomPanelState {
    pub fn log_output(&mut self, msg: impl Into<String>) {
        self.output_lines.push(msg.into());
        if self.output_lines.len() > 800 {
            self.output_lines.drain(0..200);
        }
    }

    pub fn set_cpp_diagnostics(&mut self, source_path: &Path, items: Vec<DiagnosticItem>) {
        self.diagnostics
            .retain(|d| d.path != source_path && !CppEngine::is_cpp_or_c(&d.path));
        self.diagnostics.extend(items);
    }

    pub fn validate_open_buffers(&mut self, buffers: &[&TextBuffer]) {
        self.diagnostics.retain(|d| {
            !buffers.iter().any(|b| {
                b.path.as_deref() == Some(d.path.as_path()) && is_syntax_checked_ext(&d.path)
            })
        });

        for buf in buffers {
            let Some(path) = buf.path.as_ref() else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "json" {
                let text = buf.rope.to_string();
                if let Err(err) = serde_json::from_str::<Value>(&text) {
                    self.diagnostics.push(DiagnosticItem {
                        path: path.clone(),
                        line: err.line().saturating_sub(1),
                        col: err.column().saturating_sub(1),
                        message: format!("JSON: {err}"),
                        severity: DiagnosticSeverity::Error,
                    });
                }
            } else if ext == "toml" {
                let text = buf.rope.to_string();
                if let Err(err) = text.parse::<toml::Value>() {
                    let (line, col) = err
                        .span()
                        .map(|sp| offset_to_line_col(&text, sp.start))
                        .unwrap_or((0, 0));
                    self.diagnostics.push(DiagnosticItem {
                        path: path.clone(),
                        line,
                        col,
                        message: format!("TOML: {}", err.message()),
                        severity: DiagnosticSeverity::Error,
                    });
                }
            }
        }
    }

    pub fn run_cargo_check(&mut self, root: Option<&Path>) {
        let Some(root) = root else {
            self.log_output("No workspace folder open.");
            return;
        };
        if !root.join("Cargo.toml").exists() {
            self.log_output("No Cargo.toml found in workspace root.");
            return;
        }
        if self.checking_cargo {
            return;
        }
        let root_buf = root.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.cargo_rx = Some(rx);
        self.checking_cargo = true;
        self.log_output(format!(
            "Running `cargo check --message-format=json` in {}...",
            root.display()
        ));

        thread::spawn(move || {
            let mut diags = Vec::new();
            let mut logs = Vec::new();

            let mut cmd = Command::new("cargo");
            cmd.current_dir(&root_buf)
                .args(["check", "--message-format=json"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let out = cmd.output();

            match out {
                Ok(output) => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    for line in stdout.lines() {
                        if let Ok(val) = serde_json::from_str::<Value>(line)
                            && val.get("reason").and_then(|r| r.as_str())
                                == Some("compiler-message")
                            && let Some(msg) = val.get("message")
                        {
                            let level =
                                msg.get("level").and_then(|l| l.as_str()).unwrap_or("error");
                            let text = msg.get("message").and_then(|m| m.as_str()).unwrap_or("");
                            let severity = match level {
                                "warning" => DiagnosticSeverity::Warning,
                                "note" | "help" => DiagnosticSeverity::Info,
                                _ => DiagnosticSeverity::Error,
                            };
                            if let Some(spans) = msg.get("spans").and_then(|s| s.as_array())
                                && let Some(primary) = spans.iter().find(|s| {
                                    s.get("is_primary")
                                        .and_then(|b| b.as_bool())
                                        .unwrap_or(false)
                                })
                                && let Some(fname) =
                                    primary.get("file_name").and_then(|f| f.as_str())
                            {
                                let line_no = primary
                                    .get("line_start")
                                    .and_then(|n| n.as_u64())
                                    .unwrap_or(1)
                                    .saturating_sub(1)
                                    as usize;
                                let col_no = primary
                                    .get("column_start")
                                    .and_then(|n| n.as_u64())
                                    .unwrap_or(1)
                                    .saturating_sub(1)
                                    as usize;
                                diags.push(DiagnosticItem {
                                    path: root_buf.join(fname),
                                    line: line_no,
                                    col: col_no,
                                    message: text.to_string(),
                                    severity,
                                });
                            }
                        }
                    }
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    for l in stderr.lines().take(50) {
                        logs.push(l.to_string());
                    }
                    logs.push(format!("cargo check finished (exit: {})", output.status));
                }
                Err(e) => {
                    logs.push(format!("Failed to run cargo check: {e}"));
                }
            }
            let _ = tx.send((diags, logs));
        });
    }

    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.cargo_rx
            && let Ok((diags, logs)) = rx.try_recv()
        {
            self.checking_cargo = false;
            self.diagnostics
                .retain(|d| is_syntax_checked_ext(&d.path) || CppEngine::is_cpp_or_c(&d.path));
            self.diagnostics.extend(diags);
            for l in logs {
                self.log_output(l);
            }
            self.cargo_rx = None;
            return true;
        }
        false
    }

    pub fn error_warning_counts(&self) -> (usize, usize) {
        let mut errs = 0;
        let mut warns = 0;
        for d in &self.diagnostics {
            match d.severity {
                DiagnosticSeverity::Error => errs += 1,
                DiagnosticSeverity::Warning => warns += 1,
                DiagnosticSeverity::Info => {}
            }
        }
        (errs, warns)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &VsTheme,
        terminal: &mut TerminalManager,
        font_size: f32,
        workspace_root: Option<&Path>,
        active_is_cpp: bool,
        panel_settled: bool,
    ) -> PanelAction {
        self.poll();
        let mut action = PanelAction::None;

        let tab_bar_h = 34.0;
        let (bar_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), tab_bar_h), Sense::hover());
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::ZERO, theme.panel_bg);
        ui.painter().hline(
            bar_rect.min.x..=bar_rect.max.x,
            bar_rect.max.y,
            Stroke::new(1.0, theme.panel_border),
        );

        let right_w = 90.0f32.min((bar_rect.width() * 0.28).max(58.0));
        let tabs_rect = egui::Rect::from_min_max(
            bar_rect.min,
            Pos2::new(
                (bar_rect.max.x - right_w).max(bar_rect.min.x + 80.0),
                bar_rect.max.y,
            ),
        );
        let mut bar_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(tabs_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        bar_ui.set_clip_rect(tabs_rect);
        bar_ui.add_space(10.0);

        let (errs, warns) = self.error_warning_counts();
        let prob_label = if errs + warns > 0 {
            format!("PROBLEMS ({})", errs + warns)
        } else {
            "PROBLEMS".to_string()
        };

        let tabs = [
            (BottomTab::Problems, prob_label.as_str()),
            (BottomTab::Output, "OUTPUT"),
            (BottomTab::DebugConsole, "DEBUG CONSOLE"),
            (BottomTab::Terminal, "TERMINAL"),
        ];

        for (tab, label) in tabs {
            let active = self.active_tab == tab;
            let fg = if active {
                theme.panel_title_active_fg
            } else {
                theme.panel_title_inactive_fg
            };
            let lbl_g = bar_ui.painter().layout_no_wrap(
                label.to_string(),
                FontId::new(10.5, FontFamily::Proportional),
                fg,
            );
            let tab_w = (lbl_g.size().x + 12.0).max(48.0);
            let (t_rect, t_resp) =
                bar_ui.allocate_exact_size(vec2(tab_w, tab_bar_h - 4.0), Sense::click());
            if t_resp.hovered() && !active {
                bar_ui.painter().rect_filled(
                    t_rect.shrink2(vec2(2.0, 4.0)),
                    CornerRadius::same(6),
                    theme.list_hover_bg,
                );
            }
            let draw_fg = if active || t_resp.hovered() {
                theme.panel_title_active_fg
            } else {
                theme.panel_title_inactive_fg
            };
            bar_ui.painter().galley(
                Pos2::new(
                    t_rect.center().x - lbl_g.size().x * 0.5,
                    t_rect.center().y - lbl_g.size().y * 0.5,
                ),
                lbl_g,
                draw_fg,
            );
            if active {
                bar_ui.painter().hline(
                    (t_rect.min.x + 6.0)..=(t_rect.max.x - 6.0),
                    t_rect.max.y,
                    Stroke::new(2.0, theme.panel_title_active_border),
                );
            }
            if t_resp.clicked() {
                self.active_tab = tab;
            }
            bar_ui.add_space(2.0);
        }

        // Right-side panel actions
        let right_rect = egui::Rect::from_min_max(
            Pos2::new(tabs_rect.max.x, bar_rect.min.y),
            Pos2::new(bar_rect.max.x - 8.0, bar_rect.max.y),
        );
        let mut r_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        r_ui.set_clip_rect(right_rect);
        if panel_icon_btn(&mut r_ui, theme, codicon::CLOSE, "Close Panel") {
            action = PanelAction::ClosePanel;
        }
        let max_icon = if self.maximized {
            codicon::CHEVRON_RIGHT
        } else {
            codicon::CHEVRON_LEFT
        };
        if panel_icon_btn(&mut r_ui, theme, max_icon, "Toggle Maximize Panel") {
            action = PanelAction::ToggleMaximize;
        }
        if self.active_tab == BottomTab::Problems {
            if active_is_cpp
                && panel_icon_btn(&mut r_ui, theme, codicon::REFRESH, "Refresh Diagnostics")
            {
                action = PanelAction::RequestCppCheck;
            } else if !active_is_cpp
                && panel_icon_btn(&mut r_ui, theme, codicon::REFRESH, "Refresh Diagnostics")
            {
                self.run_cargo_check(workspace_root);
            }
        }
        if self.active_tab == BottomTab::Output
            && panel_icon_btn(&mut r_ui, theme, codicon::CLEAR_ALL, "Clear Output")
        {
            self.output_lines.clear();
        }
        if self.active_tab == BottomTab::DebugConsole
            && panel_icon_btn(&mut r_ui, theme, codicon::CLEAR_ALL, "Clear Console")
        {
            self.debug_lines.clear();
        }

        match self.active_tab {
            BottomTab::Terminal => {
                terminal.show(ui, theme, font_size, workspace_root, panel_settled);
            }
            BottomTab::Problems => {
                ScrollArea::vertical()
                    .id_salt("problems_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add_space(4.0);
                        if self.checking_cargo {
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new("Running cargo check...")
                                        .size(12.5)
                                        .color(theme.muted_fg),
                                );
                            });
                        }
                        if self.diagnostics.is_empty() && !self.checking_cargo {
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(
                                        "No problems have been detected in the workspace.",
                                    )
                                    .size(12.5)
                                    .color(theme.muted_fg),
                                );
                            });
                        }
                        for d in &self.diagnostics {
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 24.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    r.shrink2(vec2(6.0, 1.0)),
                                    CornerRadius::same(6),
                                    theme.list_hover_bg,
                                );
                            }
                            let (icon, col) = match d.severity {
                                DiagnosticSeverity::Error => (codicon::ERROR, theme.error_fg),
                                DiagnosticSeverity::Warning => (codicon::WARNING, theme.warning_fg),
                                DiagnosticSeverity::Info => (codicon::INFO, theme.info_fg),
                            };
                            ui.painter().text(
                                Pos2::new(r.min.x + 14.0, r.center().y),
                                Align2::LEFT_CENTER,
                                icon.to_string(),
                                FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
                                col,
                            );
                            let fname = d.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            let txt = format!("{}   {}:{}", d.message, fname, d.line + 1);
                            let txt_clip = egui::Rect::from_min_max(
                                Pos2::new(r.min.x + 34.0, r.min.y),
                                Pos2::new((r.max.x - 12.0).max(r.min.x + 50.0), r.max.y),
                            );
                            ui.painter().with_clip_rect(txt_clip).text(
                                Pos2::new(r.min.x + 34.0, r.center().y),
                                Align2::LEFT_CENTER,
                                &txt,
                                FontId::new(12.5, FontFamily::Proportional),
                                theme.side_bar_fg,
                            );
                            if resp.on_hover_text(txt).clicked() {
                                action = PanelAction::JumpToDiagnostic {
                                    path: d.path.clone(),
                                    line: d.line,
                                    col: d.col,
                                };
                            }
                        }
                    });
            }
            BottomTab::Output => {
                ScrollArea::vertical()
                    .id_salt("output_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_width((w - 28.0).max(120.0));
                                for line in &self.output_lines {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(line)
                                                .font(FontId::new(12.5, FontFamily::Monospace))
                                                .color(theme.side_bar_fg),
                                        )
                                        .wrap(),
                                    );
                                }
                            });
                    });
            }
            BottomTab::DebugConsole => {
                ScrollArea::vertical()
                    .id_salt("debug_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_width((w - 28.0).max(120.0));
                                for line in &self.debug_lines {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(line)
                                                .font(FontId::new(12.5, FontFamily::Monospace))
                                                .color(theme.side_bar_fg),
                                        )
                                        .wrap(),
                                    );
                                }
                            });
                    });
            }
        }

        action
    }
}

fn panel_icon_btn(ui: &mut Ui, theme: &VsTheme, glyph: char, tip: &str) -> bool {
    let (raw_rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let rect = paint_tactile_icon_bg(
        ui,
        theme,
        raw_rect,
        6,
        false,
        theme.list_hover_bg,
        hover_t,
        press_t,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())),
        theme.side_bar_fg,
    );
    resp.on_hover_text(tip).clicked()
}

fn is_syntax_checked_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "json" | "toml"))
}

fn offset_to_line_col(text: &str, offset: usize) -> (usize, usize) {
    let mut line = 0usize;
    let mut col = 0usize;
    for (i, ch) in text.char_indices() {
        if i >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_json_and_toml_open_buffers() {
        let mut panel = BottomPanelState::default();
        let mut bad_json = TextBuffer::from_str_with_title("test.json", "{\n  \"a\": \n}");
        bad_json.path = Some(PathBuf::from("test.json"));
        let mut bad_toml = TextBuffer::from_str_with_title("Cargo.toml", "[package\nname = \"x\"");
        bad_toml.path = Some(PathBuf::from("Cargo.toml"));

        panel.validate_open_buffers(&[&bad_json, &bad_toml]);
        let (errs, _) = panel.error_warning_counts();
        assert_eq!(errs, 2);
    }
}
