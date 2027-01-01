use crate::editor::read_clipboard_text;
use crate::icons::{FONT_CODICON, codicon};
use crate::theme::{VsTheme, VsThemeKind, paint_tactile_icon_bg, tactile_button_state};
use egui::{
    Align2, Color32, CornerRadius, Event, EventFilter, FontFamily, FontId, Galley, Id, Key,
    MouseWheelUnit, PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextFormat, Ui,
    text::LayoutJob, vec2,
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    PowerShell,
    Cmd,
    Bash,
    Sh,
}

impl ShellKind {
    pub fn default_for_os() -> Self {
        if cfg!(windows) {
            Self::PowerShell
        } else {
            Self::Bash
        }
    }

    pub fn secondary_for_os() -> Self {
        if cfg!(windows) {
            Self::Cmd
        } else {
            Self::Sh
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PowerShell => "powershell",
            Self::Cmd => "cmd",
            Self::Bash => "bash",
            Self::Sh => "sh",
        }
    }

    pub fn icon(self) -> char {
        match self {
            Self::PowerShell => codicon::TERMINAL_POWERSHELL,
            Self::Cmd | Self::Bash | Self::Sh => codicon::TERMINAL_CMD,
        }
    }
}

type TermRenderKey = (
    u64,
    VsThemeKind,
    u32,
    u16,
    u16,
    Option<((u16, u16), (u16, u16))>,
);

pub struct TerminalSession {
    pub id: usize,
    pub title: String,
    pub shell: ShellKind,
    parser: Arc<Mutex<vt100::Parser>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    _child: Box<dyn Child + Send + Sync>,
    pub rows: u16,
    pub cols: u16,
    #[allow(dead_code)]
    pub alive: Arc<Mutex<bool>>,
    sel_start: Option<(u16, u16)>,
    sel_end: Option<(u16, u16)>,
    render_rev: Arc<AtomicU64>,
    cached_key: Option<TermRenderKey>,
    cached_bg_runs: Vec<(u16, u16, u16, Color32)>, // (row, start_col, span_cols, color)
    cached_row_galleys: Vec<(u16, Arc<Galley>)>,   // (row, shaped galley)
    cached_cursor: (u16, u16, usize, bool),        // (row, col, scrollback, hide_cursor)
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self._child.kill();
    }
}

impl TerminalSession {
    pub fn spawn(
        id: usize,
        shell: ShellKind,
        cwd: Option<&Path>,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let pty_system = native_pty_system();
        let rows = 24u16;
        let cols = 100u16;
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Failed to open PTY: {e}"))?;

        let (exe, title) = match shell {
            ShellKind::PowerShell => ("powershell.exe".to_string(), "powershell".to_string()),
            ShellKind::Cmd => ("cmd.exe".to_string(), "cmd".to_string()),
            ShellKind::Bash => {
                let sh = std::env::var("SHELL")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "bash".to_string());
                let name = Path::new(&sh)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("bash")
                    .to_string();
                (sh, name)
            }
            ShellKind::Sh => ("/bin/sh".to_string(), "sh".to_string()),
        };
        let mut cmd = CommandBuilder::new(&exe);
        if shell == ShellKind::PowerShell {
            cmd.arg("-NoLogo");
        }
        if let Some(dir) = cwd {
            cmd.cwd(dir);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to spawn {exe}: {e}"))?;
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("PTY reader error: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("PTY writer error: {e}"))?;

        let parser = Arc::new(Mutex::new(vt100::Parser::new(
            NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN),
            NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN),
            400,
        )));
        let writer_arc = Arc::new(Mutex::new(writer));
        let alive = Arc::new(Mutex::new(true));
        let render_rev = Arc::new(AtomicU64::new(1));

        let p_clone = Arc::clone(&parser);
        let w_clone = Arc::clone(&writer_arc);
        let a_clone = Arc::clone(&alive);
        let rev_clone = Arc::clone(&render_rev);
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut carry = Vec::<u8>::with_capacity(32);
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => {
                        if let Ok(mut al) = a_clone.lock() {
                            *al = false;
                        }
                        rev_clone.fetch_add(1, Ordering::Relaxed);
                        ctx.request_repaint();
                        break;
                    }
                    Ok(n) => {
                        let chunk = &buf[..n];
                        let cursor_pos = if let Ok(mut p) = p_clone.lock() {
                            p.process(chunk);
                            p.screen().cursor_position()
                        } else {
                            (0, 0)
                        };
                        rev_clone.fetch_add(1, Ordering::Relaxed);

                        // Respond to Windows ConPTY DSR (`ESC[6n`, `ESC[5n`) and DA1 (`ESC[c`, `ESC[0c`)
                        // so OpenConsole/PowerShell never deadlocks waiting for a cursor report!
                        carry.extend_from_slice(chunk);
                        let mut reply: Vec<u8> = Vec::new();
                        if contains_bytes(&carry, b"\x1b[6n") {
                            let r = cursor_pos.0.saturating_add(1);
                            let c = cursor_pos.1.saturating_add(1);
                            reply.extend_from_slice(format!("\x1b[{r};{c}R").as_bytes());
                        }
                        if contains_bytes(&carry, b"\x1b[5n") {
                            reply.extend_from_slice(b"\x1b[0n");
                        }
                        if contains_bytes(&carry, b"\x1b[c") || contains_bytes(&carry, b"\x1b[0c") {
                            reply.extend_from_slice(b"\x1b[?1;0c");
                        }
                        if !reply.is_empty() {
                            if let Ok(mut w) = w_clone.lock() {
                                let _ = w.write_all(&reply);
                                let _ = w.flush();
                            }
                            carry.clear();
                        } else if carry.len() > 16 {
                            let drain = carry.len() - 16;
                            carry.drain(0..drain);
                        }

                        ctx.request_repaint();
                    }
                }
            }
        });

        Ok(Self {
            id,
            title,
            shell,
            parser,
            writer: writer_arc,
            master: pair.master,
            _child: child,
            rows,
            cols,
            alive,
            sel_start: None,
            sel_end: None,
            render_rev,
            cached_key: None,
            cached_bg_runs: Vec::new(),
            cached_row_galleys: Vec::new(),
            cached_cursor: (0, 0, 0, false),
        })
    }

    pub fn send_bytes(&self, bytes: &[u8]) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    pub fn send_line(&self, line: &str) {
        // Send CR only (not CRLF): PSReadLine treats trailing LF after CR as Ctrl+Enter (`>>`)!
        self.send_bytes(format!("{line}\r").as_bytes());
    }

    pub fn resize_if_needed(&mut self, rows: u16, cols: u16) {
        let rows = rows.clamp(4, 200);
        let cols = cols.clamp(16, 400);
        if rows != self.rows || cols != self.cols {
            self.rows = rows;
            self.cols = cols;
            let _ = self.master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
            if let Ok(mut p) = self.parser.lock() {
                p.set_size(
                    NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN),
                    NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN),
                );
            }
            self.render_rev.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut p) = self.parser.lock() {
            p.screen_mut().clear_scrollback();
        }
        self.render_rev.fetch_add(1, Ordering::Relaxed);
        self.send_bytes(b"\x0c");
    }

    pub fn clear_render_cache(&mut self) {
        self.cached_key = None;
        self.cached_bg_runs.clear();
        self.cached_bg_runs.shrink_to_fit();
        self.cached_row_galleys.clear();
        self.cached_row_galleys.shrink_to_fit();
    }
}

pub struct TerminalManager {
    pub sessions: Vec<TerminalSession>,
    pub active_idx: usize,
    next_id: usize,
    pub last_error: Option<String>,
    user_closed_all: bool,
    pub request_focus: bool,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            active_idx: 0,
            next_id: 1,
            last_error: None,
            user_closed_all: false,
            request_focus: false,
        }
    }
}

impl TerminalManager {
    pub fn trim_memory(&mut self, clear_render_caches: bool) {
        if clear_render_caches {
            for s in &mut self.sessions {
                s.clear_render_cache();
            }
        }
        self.sessions.shrink_to_fit();
    }

    pub fn ensure_session(&mut self, cwd: Option<&Path>, ctx: egui::Context) {
        if self.sessions.is_empty() && !self.user_closed_all {
            self.new_session(ShellKind::default_for_os(), cwd, ctx);
        }
    }

    pub fn new_session(&mut self, shell: ShellKind, cwd: Option<&Path>, ctx: egui::Context) {
        self.user_closed_all = false;
        self.request_focus = true;
        let id = self.next_id;
        self.next_id += 1;
        match TerminalSession::spawn(id, shell, cwd, ctx) {
            Ok(sess) => {
                self.sessions.push(sess);
                self.active_idx = self.sessions.len() - 1;
                self.last_error = None;
            }
            Err(err) => {
                self.last_error = Some(err);
            }
        }
    }

    pub fn run_command_in_active(&mut self, cmd: &str, cwd: Option<&Path>, ctx: egui::Context) {
        self.user_closed_all = false;
        self.request_focus = true;
        self.ensure_session(cwd, ctx);
        if let Some(sess) = self.sessions.get(self.active_idx) {
            sess.send_line(cmd);
        }
    }

    pub fn kill_session(&mut self, idx: usize) {
        if idx < self.sessions.len() {
            self.sessions.remove(idx);
            if self.sessions.is_empty() {
                self.user_closed_all = true;
            }
            if self.active_idx >= self.sessions.len() {
                self.active_idx = self.sessions.len().saturating_sub(1);
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &VsTheme,
        font_size: f32,
        cwd: Option<&Path>,
        panel_settled: bool,
    ) {
        self.ensure_session(cwd, ui.ctx().clone());

        if let Some(err) = &self.last_error {
            ui.label(RichText::new(err).color(theme.error_fg));
            return;
        }
        if self.sessions.is_empty() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("No active terminal sessions.")
                        .size(12.5)
                        .color(theme.muted_fg),
                );
                let (primary_lbl, secondary_lbl) = if cfg!(windows) {
                    ("+ PowerShell", "+ Command Prompt")
                } else {
                    ("+ Shell", "+ sh")
                };
                if ui.button(primary_lbl).clicked() {
                    self.new_session(ShellKind::default_for_os(), cwd, ui.ctx().clone());
                }
                if ui.button(secondary_lbl).clicked() {
                    self.new_session(ShellKind::secondary_for_os(), cwd, ui.ctx().clone());
                }
            });
            return;
        }

        let avail = ui.available_rect_before_wrap();
        if avail.width() < 80.0 || avail.height() < 56.0 {
            return;
        }
        ui.allocate_rect(avail, Sense::hover());

        // Sleek compact top session bar so terminal output gets 100% of the right-panel width!
        let bar_h = 28.0;
        let bar_rect = Rect::from_min_max(avail.min, Pos2::new(avail.max.x, avail.min.y + bar_h));
        let term_rect = Rect::from_min_max(Pos2::new(avail.min.x, bar_rect.max.y), avail.max);
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::ZERO, theme.panel_bg);
        ui.painter().hline(
            bar_rect.min.x..=bar_rect.max.x,
            bar_rect.max.y,
            Stroke::new(1.0, theme.panel_border),
        );

        let bar_actions_w = 122.0f32.min((bar_rect.width() * 0.45).max(80.0));
        let sessions_rect = Rect::from_min_max(
            Pos2::new(bar_rect.min.x + 8.0, bar_rect.min.y + 2.0),
            Pos2::new(
                (bar_rect.max.x - bar_actions_w).max(bar_rect.min.x + 60.0),
                bar_rect.max.y - 2.0,
            ),
        );
        let actions_rect = Rect::from_min_max(
            Pos2::new(sessions_rect.max.x, bar_rect.min.y + 2.0),
            Pos2::new(bar_rect.max.x - 6.0, bar_rect.max.y - 2.0),
        );

        let mut kill_target = None;
        let mut sess_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(sessions_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        sess_ui.set_clip_rect(sessions_rect);
        sess_ui.spacing_mut().item_spacing.x = 4.0;
        for i in 0..self.sessions.len() {
            let active = i == self.active_idx;
            let title = self.sessions[i].title.clone();
            let icon = self.sessions[i].shell.icon();
            let pill_w = (title.len() as f32 * 6.8 + 44.0).clamp(76.0, 128.0);
            let (r, resp) = sess_ui.allocate_exact_size(vec2(pill_w, 22.0), Sense::click());
            if active {
                sess_ui
                    .painter()
                    .rect_filled(r, CornerRadius::same(6), theme.list_active_sel_bg);
            } else if resp.hovered() {
                sess_ui
                    .painter()
                    .rect_filled(r, CornerRadius::same(6), theme.list_hover_bg);
            }
            sess_ui.painter().text(
                Pos2::new(r.min.x + 7.0, r.center().y),
                Align2::LEFT_CENTER,
                icon.to_string(),
                FontId::new(12.5, FontFamily::Name(FONT_CODICON.into())),
                theme.side_bar_fg,
            );
            let title_clip = Rect::from_min_max(
                Pos2::new(r.min.x + 23.0, r.min.y),
                Pos2::new((r.max.x - 20.0).max(r.min.x + 28.0), r.max.y),
            );
            sess_ui.painter().with_clip_rect(title_clip).text(
                Pos2::new(r.min.x + 23.0, r.center().y),
                Align2::LEFT_CENTER,
                &title,
                FontId::new(11.5, FontFamily::Proportional),
                if active {
                    theme.list_active_sel_fg
                } else {
                    theme.side_bar_fg
                },
            );
            let del_rect =
                Rect::from_min_size(Pos2::new(r.max.x - 18.0, r.min.y + 3.0), vec2(16.0, 16.0));
            let d_resp = sess_ui.interact(
                del_rect,
                sess_ui.unique_id().with(("term_del", i)),
                Sense::click(),
            );
            if active || resp.hovered() || d_resp.hovered() {
                sess_ui.painter().text(
                    del_rect.center(),
                    Align2::CENTER_CENTER,
                    codicon::CLOSE.to_string(),
                    FontId::new(11.0, FontFamily::Name(FONT_CODICON.into())),
                    theme.muted_fg,
                );
            }
            if d_resp.clicked() {
                kill_target = Some(i);
            } else if resp.clicked() {
                self.active_idx = i;
                self.request_focus = true;
            }
        }

        let mut act_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(actions_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        act_ui.set_clip_rect(actions_rect);
        act_ui.spacing_mut().item_spacing.x = 4.0;
        let mut clear_active = false;
        if side_header_btn(
            &mut act_ui,
            theme,
            &codicon::CLEAR_ALL.to_string(),
            "Clear Terminal",
        ) {
            clear_active = true;
        }
        let (sec_btn, sec_tip, pri_btn, pri_tip) = if cfg!(windows) {
            (
                format!("{} CMD", codicon::TERMINAL_CMD),
                "New Command Prompt",
                format!("{} PS", codicon::PLUS),
                "New PowerShell Terminal",
            )
        } else {
            (
                format!("{} sh", codicon::TERMINAL_CMD),
                "New POSIX Shell (sh)",
                format!("{} Shell", codicon::PLUS),
                "New Default Terminal",
            )
        };
        if side_header_btn(&mut act_ui, theme, &sec_btn, sec_tip) {
            self.new_session(ShellKind::secondary_for_os(), cwd, ui.ctx().clone());
        }
        if side_header_btn(&mut act_ui, theme, &pri_btn, pri_tip) {
            self.new_session(ShellKind::default_for_os(), cwd, ui.ctx().clone());
        }

        if let Some(k) = kill_target {
            self.kill_session(k);
        }

        let Some(sess) = self.sessions.get_mut(self.active_idx) else {
            return;
        };
        if clear_active {
            sess.clear();
        }

        let term_font = FontId::new((font_size - 1.5).max(11.0), FontFamily::Monospace);
        let char_w = ui
            .painter()
            .layout_no_wrap("MMMMMMMMMM".to_string(), term_font.clone(), theme.editor_fg)
            .size()
            .x
            / 10.0;
        let char_w = char_w.max(6.0);
        let row_h = (term_font.size * 1.44).round().max(15.0);

        let pad_x = 12.0;
        let pad_right = 10.0;
        let pad_y = 6.0;
        let cols = ((term_rect.width() - pad_x - pad_right) / char_w)
            .floor()
            .max(16.0) as u16;
        let rows = ((term_rect.height() - pad_y * 2.0) / row_h)
            .floor()
            .max(4.0) as u16;
        if panel_settled && term_rect.width() >= 120.0 && term_rect.height() >= 48.0 {
            sess.resize_if_needed(rows, cols);
        }

        let term_id = Id::unique(("terminal_canvas", sess.id));
        let resp = ui.interact(term_rect, term_id, Sense::click_and_drag());
        if self.request_focus {
            self.request_focus = false;
            resp.request_focus();
        }
        if resp.hovered() {
            ui.set_cursor_icon(egui::CursorIcon::Text);
        }
        let primary_click = resp.clicked_by(PointerButton::Primary);
        let drag_start = resp.drag_started_by(PointerButton::Primary);
        if (primary_click || drag_start)
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
            && term_rect.contains(p)
        {
            ui.memory_mut(|m| m.request_focus(term_id));
            let c = ((p.x - term_rect.min.x - pad_x).max(0.0) / char_w) as u16;
            let r = ((p.y - term_rect.min.y - pad_y).max(0.0) / row_h) as u16;
            if drag_start {
                sess.sel_start = Some((r.min(rows - 1), c.min(cols - 1)));
                sess.sel_end = sess.sel_start;
            } else {
                sess.sel_start = None;
                sess.sel_end = None;
            }
        }
        if resp.dragged_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.latest_pos())
        {
            let c = ((p.x - term_rect.min.x - pad_x).max(0.0) / char_w) as u16;
            let r = ((p.y - term_rect.min.y - pad_y).max(0.0) / row_h) as u16;
            sess.sel_end = Some((r.min(rows - 1), c.min(cols - 1)));
        }

        if ui.rect_contains_pointer(term_rect) {
            let wheel_y = ui.input(|i| {
                let mut dy = 0.0f32;
                for ev in &i.events {
                    if let Event::MouseWheel { unit, delta, .. } = ev {
                        dy += match unit {
                            MouseWheelUnit::Point => delta.y / row_h,
                            MouseWheelUnit::Line => delta.y * 2.0,
                            MouseWheelUnit::Page => delta.y * (rows as f32 * 0.8),
                        };
                    }
                }
                dy
            });
            if wheel_y.abs() > 0.1
                && let Ok(mut p) = sess.parser.lock()
            {
                let step = wheel_y.abs().round().max(1.0) as usize;
                let cur = p.screen().scrollback();
                let next = if wheel_y > 0.0 {
                    cur.saturating_add(step)
                } else {
                    cur.saturating_sub(step)
                };
                if next != cur {
                    p.screen_mut().set_scrollback(next);
                    sess.render_rev.fetch_add(1, Ordering::Relaxed);
                }
            }
        }

        let sel_coords = normalized_sel(sess.sel_start, sess.sel_end);
        resp.context_menu(|ui| {
            if ui.button("Copy").clicked() {
                if let Some(((r0, c0), (r1, c1))) = sel_coords
                    && let Ok(p) = sess.parser.lock()
                {
                    let txt = p.screen().contents_between(r0, c0, r1, c1);
                    ui.ctx().copy_text(txt);
                }
                ui.close();
            }
            if ui.button("Paste").clicked() {
                if let Some(txt) = read_clipboard_text() {
                    sess.send_bytes(txt.as_bytes());
                }
                ui.close();
            }
            if ui.button("Clear Terminal").clicked() {
                sess.clear();
                ui.close();
            }
        });

        let has_focus = ui.memory(|m| m.has_focus(term_id));
        if has_focus {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    term_id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });

            let events = ui.input(|i| i.events.clone());
            let mut copied_this_frame = false;
            for ev in events {
                match ev {
                    Event::Paste(text) => {
                        sess.send_bytes(text.as_bytes());
                    }
                    Event::Copy => {
                        if let Some(((r0, c0), (r1, c1))) = sel_coords
                            && let Ok(p) = sess.parser.lock()
                        {
                            let txt = p.screen().contents_between(r0, c0, r1, c1);
                            ui.ctx().copy_text(txt);
                            sess.sel_start = None;
                            sess.sel_end = None;
                            copied_this_frame = true;
                        }
                    }
                    Event::Text(text) => {
                        let mod_ctrl = ui.input(|i| {
                            (i.modifiers.ctrl && !i.modifiers.alt) || i.modifiers.mac_cmd
                        });
                        if !mod_ctrl && !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                            if let Ok(mut p) = sess.parser.lock()
                                && p.screen().scrollback() > 0
                            {
                                p.screen_mut().set_scrollback(0);
                                sess.render_rev.fetch_add(1, Ordering::Relaxed);
                            }
                            sess.send_bytes(text.as_bytes());
                        }
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        // Ctrl+C with non-empty selection copies instead of killing process!
                        if modifiers.ctrl
                            && key == Key::C
                            && (copied_this_frame || sel_coords.is_some())
                        {
                            if !copied_this_frame
                                && let Some(((r0, c0), (r1, c1))) = sel_coords
                                && let Ok(p) = sess.parser.lock()
                            {
                                let txt = p.screen().contents_between(r0, c0, r1, c1);
                                ui.ctx().copy_text(txt);
                                sess.sel_start = None;
                                sess.sel_end = None;
                            }
                            continue;
                        }
                        if modifiers.ctrl && modifiers.shift && key == Key::C {
                            if let Some(((r0, c0), (r1, c1))) = sel_coords
                                && let Ok(p) = sess.parser.lock()
                            {
                                let txt = p.screen().contents_between(r0, c0, r1, c1);
                                ui.ctx().copy_text(txt);
                                sess.sel_start = None;
                                sess.sel_end = None;
                            }
                            continue;
                        }
                        if modifiers.ctrl && modifiers.shift && key == Key::V {
                            if let Some(txt) = read_clipboard_text() {
                                sess.send_bytes(txt.as_bytes());
                            }
                            continue;
                        }
                        if let Some(seq) = key_to_ansi(key, modifiers) {
                            if let Ok(mut p) = sess.parser.lock()
                                && p.screen().scrollback() > 0
                            {
                                p.screen_mut().set_scrollback(0);
                                sess.render_rev.fetch_add(1, Ordering::Relaxed);
                            }
                            sess.send_bytes(seq);
                        }
                    }
                    _ => {}
                }
            }
        }

        // Zero-alloc cached row-batched Terminal rendering (re-shapes ONLY when PTY content/size/selection changes!)
        let painter = ui.painter().with_clip_rect(term_rect);
        painter.rect_filled(term_rect, CornerRadius::ZERO, theme.panel_bg);

        let rev_now = sess.render_rev.load(Ordering::Relaxed);
        let render_key: TermRenderKey = (
            rev_now,
            theme.kind,
            term_font.size.to_bits(),
            rows,
            cols,
            sel_coords,
        );

        if sess.cached_key.as_ref() != Some(&render_key)
            && let Ok(parser) = sess.parser.lock()
        {
            let screen = parser.screen();
            let (cur_row, cur_col) = screen.cursor_position();
            sess.cached_cursor = (cur_row, cur_col, screen.scrollback(), screen.hide_cursor());
            sess.cached_bg_runs.clear();
            sess.cached_row_galleys.clear();

            for r in 0..rows {
                let mut row_job = LayoutJob::default();
                let mut run_text = String::with_capacity(cols as usize);
                let mut run_fg = theme.side_bar_fg;
                let mut run_underline = false;
                let mut bg_start_c: Option<u16> = None;
                let mut bg_col = Color32::TRANSPARENT;

                for c in 0..cols {
                    let in_sel = sel_coords.is_some_and(|((r0, c0), (r1, c1))| {
                        (r > r0 || (r == r0 && c >= c0)) && (r < r1 || (r == r1 && c <= c1))
                    });

                    let (cell_txt, mut fg, mut bg, underline, is_wide_cont) = if let Some(cell) =
                        screen.cell(r, c)
                    {
                        let fg =
                            vt_color_to_egui(cell.fgcolor(), theme.side_bar_fg, theme.is_light);
                        let bg =
                            vt_color_to_egui(cell.bgcolor(), Color32::TRANSPARENT, theme.is_light);
                        let (fg, bg) = if cell.inverse() {
                            let new_fg = if bg == Color32::TRANSPARENT {
                                theme.panel_bg
                            } else {
                                bg
                            };
                            (new_fg, fg)
                        } else {
                            (fg, bg)
                        };
                        (
                            cell.contents(),
                            fg,
                            bg,
                            cell.underline(),
                            cell.is_wide_continuation(),
                        )
                    } else {
                        ("", theme.side_bar_fg, Color32::TRANSPARENT, false, false)
                    };

                    if in_sel {
                        bg = theme.editor_selection_bg;
                    }
                    if fg == Color32::TRANSPARENT {
                        fg = theme.side_bar_fg;
                    }

                    if bg != bg_col {
                        if let Some(sc) = bg_start_c
                            && bg_col != Color32::TRANSPARENT
                        {
                            sess.cached_bg_runs.push((r, sc, c - sc, bg_col));
                        }
                        bg_start_c = if bg != Color32::TRANSPARENT {
                            Some(c)
                        } else {
                            None
                        };
                        bg_col = bg;
                    }

                    if !is_wide_cont {
                        let ch_str = if cell_txt.is_empty() { " " } else { cell_txt };
                        if !run_text.is_empty() && (fg != run_fg || underline != run_underline) {
                            row_job.append(
                                &run_text,
                                0.0,
                                TextFormat {
                                    font_id: term_font.clone(),
                                    color: run_fg,
                                    underline: if run_underline {
                                        Stroke::new(1.0, run_fg)
                                    } else {
                                        Stroke::NONE
                                    },
                                    ..Default::default()
                                },
                            );
                            run_text.clear();
                        }
                        run_fg = fg;
                        run_underline = underline;
                        run_text.push_str(ch_str);
                    }
                }

                if let Some(sc) = bg_start_c
                    && bg_col != Color32::TRANSPARENT
                {
                    sess.cached_bg_runs.push((r, sc, cols - sc, bg_col));
                }

                if !run_text.trim().is_empty() || run_underline {
                    row_job.append(
                        &run_text,
                        0.0,
                        TextFormat {
                            font_id: term_font.clone(),
                            color: run_fg,
                            underline: if run_underline {
                                Stroke::new(1.0, run_fg)
                            } else {
                                Stroke::NONE
                            },
                            ..Default::default()
                        },
                    );
                }

                if !row_job.sections.is_empty() {
                    let g = painter.layout_job(row_job);
                    sess.cached_row_galleys.push((r, g));
                }
            }
            sess.cached_key = Some(render_key);
        }

        for &(r, sc, span_c, bg_col) in &sess.cached_bg_runs {
            let y = term_rect.min.y + pad_y + r as f32 * row_h;
            let bx = term_rect.min.x + pad_x + sc as f32 * char_w;
            let bw = span_c as f32 * char_w;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(bx, y), vec2(bw, row_h)),
                CornerRadius::ZERO,
                bg_col,
            );
        }
        for (r, g) in &sess.cached_row_galleys {
            let y = term_rect.min.y + pad_y + *r as f32 * row_h;
            painter.galley(
                Pos2::new(term_rect.min.x + pad_x, y + (row_h - g.size().y) * 0.5),
                Arc::clone(g),
                theme.side_bar_fg,
            );
        }

        let (cur_row, cur_col, scrollback, hide_cursor) = sess.cached_cursor;
        if scrollback == 0 && !hide_cursor {
            let cx = term_rect.min.x + pad_x + cur_col as f32 * char_w;
            let cy = term_rect.min.y + pad_y + cur_row as f32 * row_h;
            let cursor_rect = Rect::from_min_size(
                Pos2::new(cx, cy + 2.0),
                vec2(if has_focus { 2.2 } else { char_w }, row_h - 4.0),
            );
            if has_focus {
                painter.rect_filled(cursor_rect, CornerRadius::same(2), theme.editor_cursor);
            } else {
                painter.rect_stroke(
                    cursor_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.0, theme.editor_cursor),
                    StrokeKind::Inside,
                );
            }
        }
    }
}

fn side_header_btn(ui: &mut Ui, theme: &VsTheme, label: &str, tip: &str) -> bool {
    let g = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::new(11.5, FontFamily::Proportional),
        theme.side_bar_fg,
    );
    let w = (g.size().x + 10.0).max(22.0);
    let (raw_r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let r = paint_tactile_icon_bg(
        ui,
        theme,
        raw_r,
        5,
        false,
        theme.list_hover_bg,
        hover_t,
        press_t,
    );
    ui.painter().galley(
        Pos2::new(
            r.center().x - g.size().x * 0.5,
            r.center().y - g.size().y * 0.5,
        ),
        g,
        theme.side_bar_fg,
    );
    resp.on_hover_text(tip).clicked()
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn normalized_sel(
    a: Option<(u16, u16)>,
    b: Option<(u16, u16)>,
) -> Option<((u16, u16), (u16, u16))> {
    let (a, b) = (a?, b?);
    if a == b {
        return None;
    }
    if a <= b { Some((a, b)) } else { Some((b, a)) }
}

fn key_to_ansi(key: Key, mods: egui::Modifiers) -> Option<&'static [u8]> {
    if mods.ctrl {
        return match key {
            Key::C => Some(b"\x03"),
            Key::D => Some(b"\x04"),
            Key::L => Some(b"\x0c"),
            Key::Z => Some(b"\x1a"),
            Key::A => Some(b"\x01"),
            Key::E => Some(b"\x05"),
            Key::K => Some(b"\x0b"),
            Key::U => Some(b"\x15"),
            Key::W => Some(b"\x17"),
            Key::Backspace => Some(b"\x17"),
            Key::ArrowLeft => Some(b"\x1b[1;5D"),
            Key::ArrowRight => Some(b"\x1b[1;5C"),
            _ => None,
        };
    }
    match key {
        Key::Enter => Some(b"\r"),
        Key::Backspace => Some(b"\x7f"),
        Key::Tab if mods.shift => Some(b"\x1b[Z"),
        Key::Tab => Some(b"\t"),
        Key::Escape => Some(b"\x1b"),
        Key::ArrowUp => Some(b"\x1b[A"),
        Key::ArrowDown => Some(b"\x1b[B"),
        Key::ArrowRight => Some(b"\x1b[C"),
        Key::ArrowLeft => Some(b"\x1b[D"),
        Key::Home => Some(b"\x1b[H"),
        Key::End => Some(b"\x1b[F"),
        Key::Insert => Some(b"\x1b[2~"),
        Key::Delete => Some(b"\x1b[3~"),
        Key::PageUp => Some(b"\x1b[5~"),
        Key::PageDown => Some(b"\x1b[6~"),
        _ => None,
    }
}

fn vt_color_to_egui(c: vt100::Color, default: Color32, is_light: bool) -> Color32 {
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(idx) => indexed_color(idx, is_light),
    }
}

fn indexed_color(idx: u8, is_light: bool) -> Color32 {
    match idx {
        0 => {
            if is_light {
                Color32::from_rgb(0, 0, 0)
            } else {
                Color32::from_rgb(24, 24, 24)
            }
        }
        1 => Color32::from_rgb(205, 49, 49),
        2 => Color32::from_rgb(13, 188, 121),
        3 => Color32::from_rgb(229, 229, 16),
        4 => Color32::from_rgb(36, 114, 200),
        5 => Color32::from_rgb(188, 63, 188),
        6 => Color32::from_rgb(17, 168, 205),
        7 => Color32::from_rgb(229, 229, 229),
        8 => Color32::from_rgb(102, 102, 102),
        9 => Color32::from_rgb(241, 76, 76),
        10 => Color32::from_rgb(35, 209, 139),
        11 => Color32::from_rgb(245, 245, 67),
        12 => Color32::from_rgb(59, 142, 234),
        13 => Color32::from_rgb(214, 112, 214),
        14 => Color32::from_rgb(41, 184, 219),
        15 => Color32::from_rgb(229, 229, 229),
        16..=231 => {
            let i = idx - 16;
            let r = i / 36;
            let g = (i % 36) / 6;
            let b = i % 6;
            let map = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(map(r), map(g), map(b))
        }
        232..=255 => {
            let gray = 8 + (idx - 232) * 10;
            Color32::from_rgb(gray, gray, gray)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_to_ansi_and_selection_normalization() {
        let none = egui::Modifiers::NONE;
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(key_to_ansi(Key::Enter, none), Some(b"\r".as_slice()));
        assert_eq!(key_to_ansi(Key::Enter, shift), Some(b"\r".as_slice()));
        assert_eq!(key_to_ansi(Key::Backspace, ctrl), Some(b"\x17".as_slice()));
        assert_eq!(key_to_ansi(Key::Tab, shift), Some(b"\x1b[Z".as_slice()));
        assert_eq!(key_to_ansi(Key::C, ctrl), Some(b"\x03".as_slice()));
        assert_eq!(
            key_to_ansi(Key::ArrowLeft, ctrl),
            Some(b"\x1b[1;5D".as_slice())
        );

        assert_eq!(normalized_sel(Some((2, 5)), Some((2, 5))), None);
        assert_eq!(
            normalized_sel(Some((3, 10)), Some((1, 4))),
            Some(((1, 4), (3, 10)))
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn conpty_dsr_unlocks_and_runs_powershell_cleanly() {
        let ctx = egui::Context::default();
        let sess = TerminalSession::spawn(1, ShellKind::PowerShell, None, ctx).unwrap();
        sess.send_line("echo COW_TERM_OK");
        let start = std::time::Instant::now();
        let mut saw = false;
        while start.elapsed().as_millis() < 3500 {
            if let Ok(p) = sess.parser.lock()
                && p.screen().contents().contains("COW_TERM_OK")
            {
                saw = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(saw, "ConPTY did not output queued command result");
    }

    #[cfg(unix)]
    #[test]
    fn unix_pty_spawns_and_runs_shell_cleanly() {
        assert_eq!(ShellKind::default_for_os().label(), "bash");
        let ctx = egui::Context::default();
        let sess = TerminalSession::spawn(1, ShellKind::Sh, None, ctx).unwrap();
        sess.send_line("echo COW_TERM_OK");
        let start = std::time::Instant::now();
        let mut saw = false;
        while start.elapsed().as_millis() < 3500 {
            if let Ok(p) = sess.parser.lock()
                && p.screen().contents().contains("COW_TERM_OK")
            {
                saw = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(saw, "Unix PTY did not output queued command result");
    }
}
