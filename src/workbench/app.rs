use crate::anim::{Spring, ease_out_cubic};
use crate::editor::{
    EditorAction, EditorState, EditorWidget, Position, Selection, TextBuffer, read_clipboard_text,
};
use crate::icons::{
    CODICON_FONT_BYTES, FONT_CODICON, FONT_MONO_CONSOLAS, FONT_MONO_JETBRAINS, FONT_SETI,
    FONT_UI_INTER, INTER_FONT_BYTES, JETBRAINS_MONO_BYTES, SETI_FONT_BYTES, codicon, file_icon,
};
use crate::syntax::SyntaxEngine;
use crate::theme::{
    VsTheme, VsThemeKind, paint_liquid_glass_panel, paint_tactile_icon_bg, tactile_button_state,
    tactile_pill_button, tactile_rect,
};
use crate::win32::{
    configure_window_glass, extract_hwnd, local_datetime_and_next_ms, trim_process_working_set,
};
use crate::workbench::cpp::{CppEngine, CppJobResult};
use crate::workbench::explorer::{ExplorerAction, ExplorerState, OpenEditorRef};
use crate::workbench::git::{DiffViewData, GitAction, GitState, render_diff_tab};
use crate::workbench::palette::{PaletteMode, PaletteResult, PaletteState};
use crate::workbench::panel::{BottomPanelState, BottomTab, PanelAction};
use crate::workbench::search::{SearchAction, SearchState};
use crate::workbench::settings::{AppSettings, CodeFontChoice, render_settings_tab};
use crate::workbench::terminal::{ShellKind, TerminalManager};
use egui::{
    Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Key,
    MenuBar, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, ViewportCommand,
    vec2,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarView {
    Explorer,
    Search,
    SourceControl,
    RunDebug,
    Extensions,
}

pub enum TabKind {
    Welcome,
    Settings {
        search: String,
    },
    Code {
        buffer: TextBuffer,
        editor: Box<EditorState>,
    },
    Diff(DiffViewData),
}

pub struct EditorTab {
    pub id: u64,
    pub kind: TabKind,
}

impl EditorTab {
    pub fn title(&self) -> String {
        match &self.kind {
            TabKind::Welcome => "Welcome".to_string(),
            TabKind::Settings { .. } => "Settings".to_string(),
            TabKind::Code { buffer, .. } => buffer.title.clone(),
            TabKind::Diff(d) => d.title.clone(),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.kind {
            TabKind::Code { buffer, .. } => buffer.path.as_deref(),
            TabKind::Diff(d) => Some(d.path.as_path()),
            _ => None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        match &self.kind {
            TabKind::Code { buffer, .. } => buffer.dirty,
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct EditorGroup {
    pub tabs: Vec<EditorTab>,
    pub active_tab: usize,
    bc_cache: Option<(PathBuf, Option<PathBuf>, Vec<String>)>,
}

impl EditorGroup {
    pub fn active(&self) -> Option<&EditorTab> {
        self.tabs.get(self.active_tab)
    }

    pub fn active_mut(&mut self) -> Option<&mut EditorTab> {
        self.tabs.get_mut(self.active_tab)
    }
}

#[derive(Clone)]
struct Toast {
    message: String,
    created: Instant,
}

#[derive(Clone)]
struct NotificationItem {
    id: u64,
    message: String,
    time_label: String,
    read: bool,
}

pub struct CowCodeApp {
    hwnd: Option<isize>,
    settings: AppSettings,
    theme: VsTheme,
    applied_font: CodeFontChoice,
    syntax: SyntaxEngine,
    cpp: CppEngine,
    workspace_root: Option<PathBuf>,
    sidebar_view: SidebarView,
    sidebar_width_target: f32,
    sidebar_anim: Spring,
    panel_width_target: f32,
    panel_anim: Spring,
    explorer: ExplorerState,
    search: SearchState,
    git: GitState,
    terminal: TerminalManager,
    panel: BottomPanelState,
    palette: PaletteState,
    groups: Vec<EditorGroup>,
    active_group: usize,
    split_ratio: f32,
    next_tab_id: u64,
    nav_history: Vec<PathBuf>,
    nav_cursor: usize,
    toasts: Vec<Toast>,
    notifications: Vec<NotificationItem>,
    next_notif_id: u64,
    notifications_open: bool,
    dnd_mode: bool,
    last_window_title: String,
    title_bar_cache: Option<(String, VsThemeKind, Arc<egui::Galley>)>,
    run_custom_cmd: String,
    installed_extensions_cache: Option<Vec<(String, String)>>,
    last_git_poll: Instant,
    last_interaction: Instant,
    trimmed_idle: bool,
    trimmed_unfocused: bool,
    was_minimized: bool,
    pending_cpp_check: Option<(PathBuf, u64, Instant)>,
    last_cpp_checked_key: Option<(PathBuf, u64)>,
}

impl CowCodeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let hwnd = extract_hwnd(cc);
        let mut settings = AppSettings::load();
        configure_fonts(&cc.egui_ctx, settings.code_font);
        let theme = VsTheme::from_kind(settings.theme);
        theme.apply_to_ctx(&cc.egui_ctx, settings.rounded_corners);
        configure_window_glass(
            hwnd,
            !theme.is_light,
            theme.backdrop_mode(settings.liquid_glass),
        );

        let init_sidebar_w = if settings.sidebar_visible { 252.0 } else { 0.0 };
        let init_panel_w = if settings.panel_visible { 460.0 } else { 0.0 };

        let mut app = Self {
            hwnd,
            settings: settings.clone(),
            theme,
            applied_font: settings.code_font,
            syntax: SyntaxEngine::new(),
            cpp: CppEngine::new(),
            workspace_root: None,
            sidebar_view: SidebarView::Explorer,
            sidebar_width_target: 252.0,
            sidebar_anim: Spring::ios_sheet(init_sidebar_w),
            panel_width_target: 460.0,
            panel_anim: Spring::ios_sheet(init_panel_w),
            explorer: ExplorerState::default(),
            search: SearchState::default(),
            git: GitState::default(),
            terminal: TerminalManager::default(),
            panel: BottomPanelState::default(),
            palette: PaletteState::default(),
            groups: vec![EditorGroup::default()],
            active_group: 0,
            split_ratio: 0.5,
            next_tab_id: 1,
            nav_history: Vec::new(),
            nav_cursor: 0,
            toasts: Vec::new(),
            notifications: Vec::new(),
            next_notif_id: 1,
            notifications_open: false,
            dnd_mode: false,
            last_window_title: "CowCode".to_string(),
            title_bar_cache: None,
            run_custom_cmd: "cargo run".to_string(),
            installed_extensions_cache: None, // Lazy scan ONLY when Extensions view is opened
            last_git_poll: Instant::now(),
            last_interaction: Instant::now(),
            trimmed_idle: false,
            trimmed_unfocused: false,
            was_minimized: false,
            pending_cpp_check: None,
            last_cpp_checked_key: None,
        };

        let ctx = cc.egui_ctx.clone();
        if let Some(p) = initial_path {
            if p.is_dir() {
                app.open_folder(p, &ctx);
            } else if p.is_file() {
                if let Some(parent) = p.parent() {
                    app.open_folder(parent.to_path_buf(), &ctx);
                }
                app.open_file(&p);
            }
        } else if let Some(last) = settings.last_folder.take()
            && last.is_dir()
        {
            app.open_folder(last, &ctx);
        }

        if app.groups[0].tabs.is_empty() {
            app.open_welcome_tab();
        }
        app
    }

    fn alloc_tab_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    fn notify(&mut self, msg: impl Into<String>) {
        let message = msg.into();
        let (_, short_time, _) = local_datetime_and_next_ms();
        let id = self.next_notif_id;
        self.next_notif_id += 1;
        self.notifications.push(NotificationItem {
            id,
            message: message.clone(),
            time_label: short_time,
            read: self.notifications_open,
        });
        if self.notifications.len() > 25 {
            let excess = self.notifications.len() - 25;
            self.notifications.drain(0..excess);
        }
        if !self.dnd_mode && !self.notifications_open {
            self.toasts.push(Toast {
                message,
                created: Instant::now(),
            });
            if self.toasts.len() > 4 {
                self.toasts.remove(0);
            }
        }
    }

    fn trim_inactive_tab_caches(&mut self) {
        for grp in &mut self.groups {
            for (idx, tab) in grp.tabs.iter_mut().enumerate() {
                if idx != grp.active_tab
                    && let TabKind::Code { buffer, editor } = &mut tab.kind
                {
                    editor.trim_memory();
                    buffer.trim_memory();
                }
            }
        }
    }

    fn trim_all_caches(&mut self, clear_active_galleys: bool) {
        if clear_active_galleys {
            self.title_bar_cache = None;
        }
        for grp in &mut self.groups {
            if clear_active_galleys {
                grp.bc_cache = None;
            }
            for (idx, tab) in grp.tabs.iter_mut().enumerate() {
                if let TabKind::Code { buffer, editor } = &mut tab.kind {
                    if idx != grp.active_tab || clear_active_galleys {
                        editor.trim_memory();
                    } else {
                        editor.highlight_cache.trim_memory();
                    }
                    buffer.trim_memory();
                }
            }
            grp.tabs.shrink_to_fit();
        }
        self.groups.shrink_to_fit();
        self.nav_history.shrink_to_fit();
        self.explorer.trim_memory();
        self.terminal
            .trim_memory(clear_active_galleys || !self.settings.panel_visible);
        self.search.results.shrink_to_fit();
        self.toasts.shrink_to_fit();
        self.notifications.shrink_to_fit();
        self.panel.diagnostics.shrink_to_fit();
        self.panel.output_lines.shrink_to_fit();
        self.panel.debug_lines.shrink_to_fit();
        trim_process_working_set();
    }

    fn window_title_text(&self) -> String {
        let active_tab_title = self
            .groups
            .get(self.active_group)
            .and_then(|g| g.active())
            .and_then(|t| {
                if matches!(t.kind, TabKind::Welcome) {
                    None
                } else {
                    Some(t.title())
                }
            });
        format_window_title(active_tab_title.as_deref(), None)
    }

    fn open_folder(&mut self, dir: PathBuf, ctx: &egui::Context) {
        if !dir.is_dir() {
            return;
        }
        self.workspace_root = Some(dir.clone());
        self.settings.record_recent_folder(dir.clone());
        self.explorer.set_root(dir.clone(), ctx.clone());
        self.git.refresh(Some(&dir), Some(ctx.clone()));
        self.panel
            .log_output(format!("Opened workspace: {}", dir.display()));
    }

    fn open_folder_dialog(&mut self, ctx: &egui::Context) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.open_folder(dir, ctx);
        }
    }

    fn open_file_dialog(&mut self) {
        if let Some(file) = rfd::FileDialog::new().pick_file() {
            self.open_file(&file);
        }
    }

    fn open_welcome_tab(&mut self) {
        if let Some(idx) = self.groups[self.active_group]
            .tabs
            .iter()
            .position(|t| matches!(t.kind, TabKind::Welcome))
        {
            self.groups[self.active_group].active_tab = idx;
            return;
        }
        let id = self.alloc_tab_id();
        let grp = &mut self.groups[self.active_group];
        grp.tabs.push(EditorTab {
            id,
            kind: TabKind::Welcome,
        });
        grp.active_tab = grp.tabs.len() - 1;
        self.trim_inactive_tab_caches();
    }

    fn open_settings_tab(&mut self) {
        if let Some(idx) = self.groups[self.active_group]
            .tabs
            .iter()
            .position(|t| matches!(t.kind, TabKind::Settings { .. }))
        {
            self.groups[self.active_group].active_tab = idx;
            self.trim_inactive_tab_caches();
            return;
        }
        let id = self.alloc_tab_id();
        let grp = &mut self.groups[self.active_group];
        grp.tabs.push(EditorTab {
            id,
            kind: TabKind::Settings {
                search: String::new(),
            },
        });
        grp.active_tab = grp.tabs.len() - 1;
        self.trim_inactive_tab_caches();
    }

    fn next_untitled_index(&self) -> usize {
        lowest_unused_untitled_index(self.groups.iter().flat_map(|grp| {
            grp.tabs.iter().filter_map(|tab| match &tab.kind {
                TabKind::Code { buffer, .. } if buffer.path.is_none() => {
                    Some(buffer.title.as_str())
                }
                _ => None,
            })
        }))
    }

    fn open_new_untitled(&mut self) {
        let idx_num = self.next_untitled_index();
        let buffer = TextBuffer::new_untitled(idx_num);
        let mut editor = self.make_editor_state();
        editor.request_editor_focus = true;
        let id = self.alloc_tab_id();
        let grp = &mut self.groups[self.active_group];
        if grp.tabs.len() == 1 && matches!(grp.tabs[0].kind, TabKind::Welcome) {
            grp.tabs.clear();
        }
        grp.tabs.push(EditorTab {
            id,
            kind: TabKind::Code { buffer, editor },
        });
        grp.active_tab = grp.tabs.len() - 1;
        self.trim_inactive_tab_caches();
    }

    fn open_file(&mut self, path: &Path) {
        for (g_idx, grp) in self.groups.iter_mut().enumerate() {
            if let Some(t_idx) = grp
                .tabs
                .iter()
                .position(|t| matches!(&t.kind, TabKind::Code { buffer, .. } if buffer.path.as_deref() == Some(path)))
            {
                grp.active_tab = t_idx;
                if let TabKind::Code { editor, .. } = &mut grp.tabs[t_idx].kind {
                    editor.request_editor_focus = true;
                }
                self.active_group = g_idx;
                self.trim_inactive_tab_caches();
                return;
            }
        }

        match TextBuffer::from_file(path) {
            Ok(mut buffer) => {
                if self.git.git_installed
                    && let Some(root) = &self.workspace_root
                {
                    buffer.git_head_text = GitState::load_head_text(root, path);
                }
                let mut editor = self.make_editor_state();
                editor.request_editor_focus = true;
                let id = self.alloc_tab_id();
                let grp = &mut self.groups[self.active_group];
                if grp.tabs.len() == 1 && matches!(grp.tabs[0].kind, TabKind::Welcome) {
                    grp.tabs.clear();
                }
                grp.tabs.push(EditorTab {
                    id,
                    kind: TabKind::Code { buffer, editor },
                });
                grp.active_tab = grp.tabs.len() - 1;

                self.trim_inactive_tab_caches();
                self.record_nav(path.to_path_buf());
                self.validate_diagnostics();
                if self.settings.cpp_live_check && CppEngine::is_cpp_or_c(path) {
                    self.pending_cpp_check = Some((
                        path.to_path_buf(),
                        1,
                        Instant::now() - Duration::from_secs(1),
                    ));
                }
            }
            Err(e) => {
                self.notify(format!("Cannot open {}: {e}", path.display()));
            }
        }
    }

    fn open_file_at(&mut self, path: &Path, line: usize, col: usize) {
        self.open_file(path);
        if let Some(tab) = self.groups[self.active_group].active_mut()
            && let TabKind::Code { buffer, editor } = &mut tab.kind
        {
            let pos = buffer.clamp_pos(Position::new(line, col));
            buffer.set_single_cursor(Selection::caret(pos));
            let row_h = (editor.font_size * editor.line_height_mult).round();
            editor.scroll_to_line(pos.line, row_h, 420.0);
            editor.request_editor_focus = true;
        }
    }

    fn open_diff_tab(&mut self, diff: DiffViewData) {
        let id = self.alloc_tab_id();
        let grp = &mut self.groups[self.active_group];
        if let Some(idx) = grp
            .tabs
            .iter()
            .position(|t| matches!(&t.kind, TabKind::Diff(d) if d.path == diff.path))
        {
            grp.tabs[idx].kind = TabKind::Diff(diff);
            grp.active_tab = idx;
            return;
        }
        grp.tabs.push(EditorTab {
            id,
            kind: TabKind::Diff(diff),
        });
        grp.active_tab = grp.tabs.len() - 1;
        self.trim_inactive_tab_caches();
    }

    fn record_nav(&mut self, path: PathBuf) {
        if self.nav_history.get(self.nav_cursor) == Some(&path) {
            return;
        }
        if self.nav_cursor + 1 < self.nav_history.len() {
            self.nav_history.truncate(self.nav_cursor + 1);
        }
        self.nav_history.push(path);
        if self.nav_history.len() > 64 {
            let excess = self.nav_history.len() - 64;
            self.nav_history.drain(0..excess);
            self.nav_history.shrink_to_fit();
        }
        self.nav_cursor = self.nav_history.len().saturating_sub(1);
    }

    fn make_editor_state(&self) -> Box<EditorState> {
        let mut s = EditorState::default();
        s.font_size = self.settings.font_size;
        s.line_height_mult = self.settings.line_height_mult;
        s.tab_size = self.settings.tab_size;
        s.insert_spaces = self.settings.insert_spaces;
        s.show_line_numbers = self.settings.show_line_numbers;
        s.show_minimap = self.settings.show_minimap;
        s.show_indent_guides = self.settings.show_indent_guides;
        s.auto_close_pairs = self.settings.auto_close_pairs;
        s.render_whitespace = self.settings.render_whitespace;
        s.smooth_animations = self.settings.smooth_animations;
        Box::new(s)
    }

    fn sync_editor_settings(&mut self, ctx: &egui::Context) {
        if self.applied_font != self.settings.code_font {
            configure_fonts(ctx, self.settings.code_font);
            self.applied_font = self.settings.code_font;
        }
        for grp in &mut self.groups {
            for tab in &mut grp.tabs {
                if let TabKind::Code { editor, .. } = &mut tab.kind {
                    editor.font_size = self.settings.font_size;
                    editor.line_height_mult = self.settings.line_height_mult;
                    editor.tab_size = self.settings.tab_size;
                    editor.insert_spaces = self.settings.insert_spaces;
                    editor.show_line_numbers = self.settings.show_line_numbers;
                    editor.show_minimap = self.settings.show_minimap;
                    editor.show_indent_guides = self.settings.show_indent_guides;
                    editor.auto_close_pairs = self.settings.auto_close_pairs;
                    editor.render_whitespace = self.settings.render_whitespace;
                    editor.smooth_animations = self.settings.smooth_animations;
                    editor.invalidate_visual_caches();
                }
            }
        }
    }

    fn apply_theme_and_glass(&mut self, ctx: &egui::Context) {
        self.theme = VsTheme::from_kind(self.settings.theme);
        self.theme.apply_to_ctx(ctx, self.settings.rounded_corners);
        configure_window_glass(
            self.hwnd,
            !self.theme.is_light,
            self.theme.backdrop_mode(self.settings.liquid_glass),
        );
        for grp in &mut self.groups {
            for tab in &mut grp.tabs {
                if let TabKind::Code { editor, .. } = &mut tab.kind {
                    editor.invalidate_visual_caches();
                }
            }
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, kind: VsThemeKind) {
        self.settings.theme = kind;
        self.settings.save();
        self.apply_theme_and_glass(ctx);
    }

    fn save_active_tab(&mut self, ctx: &egui::Context) {
        let mut save_err: Option<String> = None;
        let mut saved_path: Option<PathBuf> = None;
        let mut cpp_check_payload: Option<(PathBuf, String)> = None;
        let mut needs_save_as = false;

        if let Some(tab) = self.groups[self.active_group].active_mut()
            && let TabKind::Code { buffer, .. } = &mut tab.kind
        {
            if let Some(p) = buffer.path.clone() {
                if let Err(e) = buffer.save() {
                    save_err = Some(format!("Save error: {e}"));
                } else {
                    saved_path = Some(p.clone());
                    if self.settings.cpp_live_check && CppEngine::is_cpp_or_c(&p) {
                        cpp_check_payload = Some((p, buffer.rope.to_string()));
                    }
                }
            } else {
                needs_save_as = true;
            }
        }

        if let Some(err) = save_err {
            self.notify(err);
        } else if needs_save_as {
            self.save_active_tab_as(ctx);
        } else if let Some(saved_p) = saved_path {
            let in_ws = self
                .workspace_root
                .as_ref()
                .is_some_and(|r| saved_p.starts_with(r));
            if in_ws && self.git.is_repo {
                self.git
                    .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
            }
            self.validate_diagnostics();
            if let Some((p, txt)) = cpp_check_payload {
                self.cpp
                    .check_syntax_async(p, txt, self.settings.cpp_standard, ctx.clone());
            }
            trim_process_working_set();
        }
    }

    fn save_active_tab_as(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(root) = &self.workspace_root {
            dialog = dialog.set_directory(root);
        }
        let mut saved_dest: Option<PathBuf> = None;
        let mut cpp_check_payload: Option<(PathBuf, String)> = None;
        if let Some(dest) = dialog.save_file() {
            let grp = &mut self.groups[self.active_group];
            if let Some(tab) = grp.active_mut()
                && let TabKind::Code { buffer, editor } = &mut tab.kind
            {
                if let Err(e) = buffer.save_to_path(&dest) {
                    self.notify(format!("Save As error: {e}"));
                } else {
                    editor.invalidate_visual_caches();
                    saved_dest = Some(dest.clone());
                    if self.settings.cpp_live_check && CppEngine::is_cpp_or_c(&dest) {
                        cpp_check_payload = Some((dest, buffer.rope.to_string()));
                    }
                }
            }
        }
        if let Some(dest) = saved_dest {
            self.groups[self.active_group].bc_cache = None;
            self.record_nav(dest.clone());
            if self
                .workspace_root
                .as_ref()
                .is_some_and(|r| dest.starts_with(r))
            {
                self.explorer.refresh(ctx.clone());
                if self.git.is_repo {
                    self.git
                        .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                }
            }
            self.validate_diagnostics();
            if let Some((p, txt)) = cpp_check_payload {
                self.cpp
                    .check_syntax_async(p, txt, self.settings.cpp_standard, ctx.clone());
            }
            trim_process_working_set();
        }
    }

    fn save_all(&mut self, ctx: &egui::Context) {
        let mut saved_any = false;
        let mut saved_in_ws = false;
        let ws = self.workspace_root.as_deref();
        for grp in &mut self.groups {
            for tab in &mut grp.tabs {
                if let TabKind::Code { buffer, .. } = &mut tab.kind
                    && buffer.dirty
                    && let Some(p) = buffer.path.clone()
                    && buffer.save().is_ok()
                {
                    saved_any = true;
                    if ws.is_some_and(|r| p.starts_with(r)) {
                        saved_in_ws = true;
                    }
                }
            }
        }
        if saved_any {
            if saved_in_ws && self.git.is_repo {
                self.git
                    .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
            }
            self.validate_diagnostics();
            trim_process_working_set();
            self.notify("Saved all open files.");
        }
    }

    fn prune_closed_file_state(&mut self) {
        self.panel.diagnostics.retain(|d| {
            !CppEngine::is_cpp_or_c(&d.path)
                || self
                    .groups
                    .iter()
                    .any(|g| g.tabs.iter().any(|t| t.path() == Some(d.path.as_path())))
        });
        self.panel.diagnostics.shrink_to_fit();
        if let Some((ref p, _, _)) = self.pending_cpp_check {
            let still_open = self
                .groups
                .iter()
                .any(|g| g.tabs.iter().any(|t| t.path() == Some(p.as_path())));
            if !still_open {
                self.pending_cpp_check = None;
            }
        }
        if let Some((ref p, _)) = self.last_cpp_checked_key {
            let still_open = self
                .groups
                .iter()
                .any(|g| g.tabs.iter().any(|t| t.path() == Some(p.as_path())));
            if !still_open {
                self.last_cpp_checked_key = None;
            }
        }
        self.trim_inactive_tab_caches();
        trim_process_working_set();
    }

    fn close_tab(&mut self, group_idx: usize, tab_idx: usize) {
        if group_idx >= self.groups.len() || tab_idx >= self.groups[group_idx].tabs.len() {
            return;
        }
        self.groups[group_idx].tabs.remove(tab_idx);
        self.groups[group_idx].bc_cache = None;
        self.groups[group_idx].tabs.shrink_to_fit();
        let len = self.groups[group_idx].tabs.len();
        if len == 0 {
            if self.groups.len() > 1 {
                self.groups.remove(group_idx);
                self.groups.shrink_to_fit();
                self.active_group = self.active_group.min(self.groups.len() - 1);
            } else {
                self.groups[0].active_tab = 0;
            }
        } else if self.groups[group_idx].active_tab >= len {
            self.groups[group_idx].active_tab = len - 1;
        }
        self.prune_closed_file_state();
        self.request_focus_active_editor();
    }

    fn close_all_in_group(&mut self, group_idx: usize) {
        if group_idx >= self.groups.len() {
            return;
        }
        if self.groups.len() > 1 {
            self.groups.remove(group_idx);
            self.groups.shrink_to_fit();
            self.active_group = self.active_group.min(self.groups.len() - 1);
        } else {
            self.groups[0].tabs.clear();
            self.groups[0].tabs.shrink_to_fit();
            self.groups[0].bc_cache = None;
            self.groups[0].active_tab = 0;
        }
        self.prune_closed_file_state();
    }

    fn split_editor_right(&mut self) {
        if self.groups.len() >= 2 {
            self.active_group = 1;
            return;
        }
        let mut second = EditorGroup::default();
        if let Some(cur) = self.groups[0].active() {
            let new_kind = match &cur.kind {
                TabKind::Welcome => TabKind::Welcome,
                TabKind::Settings { search } => TabKind::Settings {
                    search: search.clone(),
                },
                TabKind::Diff(d) => TabKind::Diff(d.clone()),
                TabKind::Code { buffer, .. } => TabKind::Code {
                    buffer: buffer.clone_for_split(),
                    editor: self.make_editor_state(),
                },
            };
            let id = self.alloc_tab_id();
            second.tabs.push(EditorTab { id, kind: new_kind });
        }
        self.groups.push(second);
        self.active_group = 1;
    }

    fn request_focus_active_editor(&mut self) {
        if let Some(tab) = self.groups[self.active_group].active_mut()
            && let TabKind::Code { editor, .. } = &mut tab.kind
        {
            editor.request_editor_focus = true;
        }
    }

    fn active_is_cpp(&self) -> bool {
        self.groups[self.active_group]
            .active()
            .and_then(|t| t.path())
            .is_some_and(CppEngine::is_cpp_or_c)
    }

    fn validate_diagnostics(&mut self) {
        let bufs: Vec<&TextBuffer> = self
            .groups
            .iter()
            .flat_map(|g| g.tabs.iter())
            .filter_map(|t| match &t.kind {
                TabKind::Code { buffer, .. } => Some(buffer),
                _ => None,
            })
            .collect();
        self.panel.validate_open_buffers(&bufs);
    }

    fn toggle_sidebar(&mut self, show: Option<bool>) {
        let next = show.unwrap_or(!self.settings.sidebar_visible);
        self.settings.sidebar_visible = next;
        let target = if next { self.sidebar_width_target } else { 0.0 };
        if self.settings.smooth_animations {
            self.sidebar_anim.set_target(target);
        } else {
            self.sidebar_anim.snap_to(target);
        }
        self.settings.save();
    }

    fn toggle_panel(&mut self, show: Option<bool>) {
        let next = show.unwrap_or(!self.settings.panel_visible);
        self.settings.panel_visible = next;
        let target = if next {
            if self.panel.maximized {
                680.0
            } else {
                self.panel_width_target
            }
        } else {
            0.0
        };
        if self.settings.smooth_animations {
            self.panel_anim.set_target(target);
        } else {
            self.panel_anim.snap_to(target);
        }
        self.settings.save();
    }

    fn run_command(&mut self, ctx: &egui::Context, cmd_id: &str) {
        match cmd_id {
            "run.cpp_or_project" => self.run_active_project(ctx),
            "file.open_folder" => self.open_folder_dialog(ctx),
            "file.open_file" => self.open_file_dialog(),
            "file.new_file" => self.open_new_untitled(),
            "file.save" => self.save_active_tab(ctx),
            "file.save_as" => self.save_active_tab_as(ctx),
            "file.save_all" => self.save_all(ctx),
            "file.close_tab" => {
                let g = self.active_group;
                let t = self.groups[g].active_tab;
                self.close_tab(g, t);
            }
            "view.split_right" => self.split_editor_right(),
            "view.toggle_sidebar" => self.toggle_sidebar(None),
            "view.toggle_panel" => self.toggle_panel(None),
            "view.toggle_terminal" => {
                if self.settings.panel_visible && self.panel.active_tab == BottomTab::Terminal {
                    self.toggle_panel(Some(false));
                } else {
                    self.panel.active_tab = BottomTab::Terminal;
                    self.toggle_panel(Some(true));
                }
            }
            "terminal.new" => {
                self.panel.active_tab = BottomTab::Terminal;
                self.toggle_panel(Some(true));
                self.terminal.new_session(
                    ShellKind::default_for_os(),
                    self.workspace_root.as_deref(),
                    ctx.clone(),
                );
            }
            "view.explorer" => {
                self.sidebar_view = SidebarView::Explorer;
                self.toggle_sidebar(Some(true));
            }
            "view.search" => {
                self.sidebar_view = SidebarView::Search;
                self.search.focus_query = true;
                self.toggle_sidebar(Some(true));
            }
            "view.git" => {
                self.sidebar_view = SidebarView::SourceControl;
                self.toggle_sidebar(Some(true));
                self.git
                    .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
            }
            "view.run" => {
                self.sidebar_view = SidebarView::RunDebug;
                self.toggle_sidebar(Some(true));
            }
            "view.extensions" => {
                self.sidebar_view = SidebarView::Extensions;
                if self.installed_extensions_cache.is_none() {
                    self.installed_extensions_cache = Some(scan_local_vscode_extensions());
                }
                self.toggle_sidebar(Some(true));
            }
            "view.minimap" => {
                self.settings.show_minimap = !self.settings.show_minimap;
                self.sync_editor_settings(ctx);
                self.settings.save();
            }
            "view.whitespace" => {
                self.settings.render_whitespace = !self.settings.render_whitespace;
                self.sync_editor_settings(ctx);
                self.settings.save();
            }
            "view.zoom_in" => {
                self.settings.font_size = (self.settings.font_size + 1.0).clamp(10.0, 28.0);
                self.sync_editor_settings(ctx);
                self.settings.save();
            }
            "view.zoom_out" => {
                self.settings.font_size = (self.settings.font_size - 1.0).clamp(10.0, 28.0);
                self.sync_editor_settings(ctx);
                self.settings.save();
            }
            "edit.find" => {
                if let Some(tab) = self.groups[self.active_group].active_mut()
                    && let TabKind::Code { editor, .. } = &mut tab.kind
                {
                    editor.find.open = true;
                    editor.find.replace_open = false;
                    editor.find.focus_input = true;
                    editor.find.opened_at = Instant::now();
                }
            }
            "edit.replace" => {
                if let Some(tab) = self.groups[self.active_group].active_mut()
                    && let TabKind::Code { editor, .. } = &mut tab.kind
                {
                    editor.find.open = true;
                    editor.find.replace_open = true;
                    editor.find.focus_input = true;
                    editor.find.opened_at = Instant::now();
                }
            }
            "edit.comment" => {
                if let Some(tab) = self.groups[self.active_group].active_mut()
                    && let TabKind::Code { buffer, editor } = &mut tab.kind
                {
                    let p = self.syntax.comment_prefix(buffer.path.as_deref());
                    buffer.toggle_line_comment(p);
                    editor.request_editor_focus = true;
                }
                self.validate_diagnostics();
            }
            "go.line" => self.palette.open(PaletteMode::GoToLine),
            "go.file" => self.palette.open(PaletteMode::QuickOpen),
            "run.cargo_check" => {
                self.panel.active_tab = BottomTab::Problems;
                self.toggle_panel(Some(true));
                self.panel.run_cargo_check(self.workspace_root.as_deref());
            }
            "run.cargo_test" => {
                self.panel.active_tab = BottomTab::Terminal;
                self.toggle_panel(Some(true));
                self.terminal.run_command_in_active(
                    "cargo test",
                    self.workspace_root.as_deref(),
                    ctx.clone(),
                );
            }
            "git.refresh" => self
                .git
                .refresh(self.workspace_root.as_deref(), Some(ctx.clone())),
            "theme.liquid_glass_dark" => self.set_theme(ctx, VsThemeKind::LiquidGlassDark),
            "theme.liquid_glass_light" => self.set_theme(ctx, VsThemeKind::LiquidGlassLight),
            "theme.dark_modern" => self.set_theme(ctx, VsThemeKind::DarkModern),
            "theme.dark_2026" => self.set_theme(ctx, VsThemeKind::Dark2026),
            "theme.dark_plus" => self.set_theme(ctx, VsThemeKind::DarkPlus),
            "theme.light_modern" => self.set_theme(ctx, VsThemeKind::LightModern),
            "prefs.settings" => self.open_settings_tab(),
            "help.welcome" => self.open_welcome_tab(),
            _ => {}
        }
    }

    fn run_cpp_check_active(&mut self, ctx: &egui::Context) {
        if let Some(tab) = self.groups[self.active_group].active()
            && let TabKind::Code { buffer, .. } = &tab.kind
            && let Some(p) = &buffer.path
            && CppEngine::is_cpp_or_c(p)
        {
            self.cpp.check_syntax_async(
                p.clone(),
                buffer.rope.to_string(),
                self.settings.cpp_standard,
                ctx.clone(),
            );
            self.panel.active_tab = BottomTab::Problems;
            self.toggle_panel(Some(true));
        } else {
            self.notify("Open a .cpp or .c file to check syntax.");
        }
    }

    fn run_active_project(&mut self, ctx: &egui::Context) {
        let mut active_cpp: Option<(PathBuf, String)> = None;
        let mut active_other: Option<PathBuf> = None;
        let mut has_unsaved_untyped = false;

        if let Some(tab) = self.groups[self.active_group].active_mut()
            && let TabKind::Code { buffer, .. } = &mut tab.kind
        {
            let text_now = buffer.rope.to_string();
            if let Some(p) = buffer.path.clone() {
                if buffer.dirty {
                    let _ = buffer.save();
                }
                if CppEngine::is_compilable_unit(&p) {
                    active_cpp = Some((p, text_now));
                } else {
                    active_other = Some(p);
                }
            } else {
                let lower_title = buffer.title.to_ascii_lowercase();
                if lower_title.ends_with(".cpp")
                    || text_now.contains("#include")
                    || text_now.contains("int main(")
                {
                    // Auto-compile even an unsaved C++ buffer cleanly via temp file!
                    let tmp = std::env::temp_dir().join("cowcode_scratch.cpp");
                    if fs::write(&tmp, text_now.as_bytes()).is_ok() {
                        active_cpp = Some((tmp, text_now));
                    }
                } else if let Some(ext) = infer_unsaved_script_ext(&lower_title, &text_now) {
                    let tmp = std::env::temp_dir().join(format!("cowcode_scratch{ext}"));
                    if fs::write(&tmp, text_now.as_bytes()).is_ok() {
                        active_other = Some(tmp);
                    }
                } else {
                    has_unsaved_untyped = true;
                }
            }
        }

        // Priority 1: Active C / C++ file compiles & runs with CowCode's inbuilt compiler!
        if let Some((src_path, src_text)) = active_cpp {
            self.panel
                .log_output(format!("Compiling {}...", src_path.display()));
            self.cpp.compile_async(
                src_path.clone(),
                src_text,
                vec![src_path],
                self.settings.cpp_standard,
                self.settings.cpp_opt_level,
                self.settings.cpp_place_exe_beside_source,
                true,
                ctx.clone(),
            );
            return;
        }

        if has_unsaved_untyped {
            self.notify(
                "Save the file with an extension (e.g. script.py, app.js, main.cpp) to run it.",
            );
            return;
        }

        // Priority 2: Active file runner (never hijack `.py`/`.js`/standalone `.rs` with an unrelated workspace `Cargo.toml`!)
        let is_ps = self
            .terminal
            .sessions
            .get(self.terminal.active_idx)
            .map_or_else(ShellKind::default_for_os, |s| s.shell)
            == ShellKind::PowerShell;
        let python_cmd = pick_python_runner();
        let (run_cwd, cmd) = resolve_non_cpp_run_target(
            active_other.as_deref(),
            self.workspace_root.as_deref(),
            &self.run_custom_cmd,
            is_ps,
            python_cmd,
        );

        self.panel.active_tab = BottomTab::Terminal;
        self.toggle_panel(Some(true));
        self.terminal
            .run_command_in_active(&cmd, run_cwd.as_deref(), ctx.clone());
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let shortcuts = ctx.input(|i| {
            let m = i.modifiers;
            let ctrl = m.ctrl || m.command;
            if i.key_pressed(Key::F1) || (ctrl && m.shift && i.key_pressed(Key::P)) {
                return Some("palette.cmd");
            }
            if ctrl && !m.shift && i.key_pressed(Key::P) {
                return Some("palette.quick");
            }
            if ctrl && !m.shift && i.key_pressed(Key::G) {
                return Some("go.line");
            }
            if ctrl && !m.shift && i.key_pressed(Key::B) {
                return Some("view.toggle_sidebar");
            }
            if ctrl && !m.shift && i.key_pressed(Key::J) {
                return Some("view.toggle_panel");
            }
            if ctrl && m.shift && i.key_pressed(Key::Backtick) {
                return Some("terminal.new");
            }
            if ctrl && !m.shift && i.key_pressed(Key::Backtick) {
                return Some("view.toggle_terminal");
            }
            if ctrl && !m.shift && i.key_pressed(Key::N) {
                return Some("file.new_file");
            }
            if ctrl && !m.shift && i.key_pressed(Key::O) {
                return Some("file.open_file");
            }
            if ctrl && m.shift && i.key_pressed(Key::S) {
                return Some("file.save_as");
            }
            if ctrl && !m.shift && i.key_pressed(Key::S) {
                return Some("file.save");
            }
            if ctrl && !m.shift && i.key_pressed(Key::W) {
                return Some("file.close_tab");
            }
            if ctrl && i.key_pressed(Key::Backslash) {
                return Some("view.split_right");
            }
            if ctrl && i.key_pressed(Key::Comma) {
                return Some("prefs.settings");
            }
            if ctrl && m.shift && i.key_pressed(Key::E) {
                return Some("view.explorer");
            }
            if ctrl && m.shift && i.key_pressed(Key::F) {
                return Some("view.search");
            }
            if ctrl && m.shift && i.key_pressed(Key::G) {
                return Some("view.git");
            }
            if ctrl && m.shift && i.key_pressed(Key::D) {
                return Some("view.run");
            }
            if ctrl && m.shift && i.key_pressed(Key::X) {
                return Some("view.extensions");
            }
            if ctrl && i.key_pressed(Key::Num1) {
                return Some("group.1");
            }
            if ctrl && i.key_pressed(Key::Num2) {
                return Some("group.2");
            }
            if i.key_pressed(Key::F5) {
                return Some("run.cpp_or_project");
            }
            if ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                return Some("view.zoom_in");
            }
            if ctrl && i.key_pressed(Key::Minus) {
                return Some("view.zoom_out");
            }
            if ctrl && (i.key_pressed(Key::PageDown) || (!m.shift && i.key_pressed(Key::Tab))) {
                return Some("tab.next");
            }
            if ctrl && (i.key_pressed(Key::PageUp) || (m.shift && i.key_pressed(Key::Tab))) {
                return Some("tab.prev");
            }
            None
        });

        match shortcuts {
            Some("palette.cmd") => self.palette.open(PaletteMode::CommandPalette),
            Some("palette.quick") => self.palette.open(PaletteMode::QuickOpen),
            Some("group.1") => {
                self.active_group = 0;
                self.request_focus_active_editor();
            }
            Some("group.2") => {
                if self.groups.len() > 1 {
                    self.active_group = 1;
                    self.request_focus_active_editor();
                }
            }
            Some("tab.next") => {
                let grp = &mut self.groups[self.active_group];
                if !grp.tabs.is_empty() {
                    grp.active_tab = (grp.active_tab + 1) % grp.tabs.len();
                }
                self.trim_inactive_tab_caches();
                self.request_focus_active_editor();
            }
            Some("tab.prev") => {
                let grp = &mut self.groups[self.active_group];
                if !grp.tabs.is_empty() {
                    grp.active_tab = grp.active_tab.checked_sub(1).unwrap_or(grp.tabs.len() - 1);
                }
                self.trim_inactive_tab_caches();
                self.request_focus_active_editor();
            }
            Some(cmd) => self.run_command(ctx, cmd),
            None => {}
        }
    }

    fn show_title_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let bar_h = 37.0;
        let frame = egui::Frame::new()
            .fill(self.theme.title_bar_bg)
            .inner_margin(egui::Margin::ZERO);

        egui::Panel::top("cowcode_title_bar")
            .exact_size(bar_h)
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                ui.painter().hline(
                    rect.min.x..=rect.max.x,
                    rect.max.y,
                    Stroke::new(1.0, self.theme.title_bar_border),
                );
                if self.theme.is_glass {
                    ui.painter().hline(
                        rect.min.x..=rect.max.x,
                        rect.min.y + 0.5,
                        Stroke::new(1.0, self.theme.glass_rim),
                    );
                }

                let left_w = 420.0f32.min((rect.width() - 260.0).max(200.0));
                let left_rect =
                    Rect::from_min_max(rect.min, Pos2::new(rect.min.x + left_w, rect.max.y));
                let right_rect =
                    Rect::from_min_max(Pos2::new(rect.max.x - 245.0, rect.min.y), rect.max);

                let drag_resp =
                    ui.interact(rect, Id::unique("titlebar_drag"), Sense::click_and_drag());
                let pointer_in_interactive_or_resize_edge =
                    ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
                        p.y <= rect.min.y + 5.0 || left_rect.contains(p) || right_rect.contains(p)
                    });
                if !pointer_in_interactive_or_resize_edge {
                    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                    if drag_resp.double_clicked() {
                        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                    }
                }

                // Left: CowCode geometric emblem + MenuBar
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(egui::Layout::left_to_right(Align::Center)),
                );
                left_ui.add_space(12.0);
                let (logo_rect, _) = left_ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                paint_cowcode_logo(&left_ui, logo_rect, self.theme.accent);
                left_ui.add_space(8.0);

                MenuBar::new().ui(&mut left_ui, |ui| {
                    ui.menu_button("File", |ui| {
                        if menu_item(ui, "New Text File", "Ctrl+N") {
                            self.open_new_untitled();
                            ui.close();
                        }
                        if menu_item(ui, "Open File...", "Ctrl+O") {
                            self.open_file_dialog();
                            ui.close();
                        }
                        if menu_item(ui, "Open Folder...", "Ctrl+K Ctrl+O") {
                            self.open_folder_dialog(&ctx);
                            ui.close();
                        }
                        ui.menu_button("Open Recent", |ui| {
                            let recents = self.settings.recent_folders.clone();
                            if recents.is_empty() {
                                ui.label("No recent folders");
                            }
                            for r in recents {
                                if ui.button(r.to_string_lossy()).clicked() {
                                    self.open_folder(r, &ctx);
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if menu_item(ui, "Save", "Ctrl+S") {
                            self.save_active_tab(&ctx);
                            ui.close();
                        }
                        if menu_item(ui, "Save As...", "Ctrl+Shift+S") {
                            self.save_active_tab_as(&ctx);
                            ui.close();
                        }
                        if menu_item(ui, "Save All", "") {
                            self.save_all(&ctx);
                            ui.close();
                        }
                        ui.checkbox(&mut self.settings.auto_save, "Auto Save");
                        ui.separator();
                        if menu_item(ui, "Close Editor", "Ctrl+W") {
                            let g = self.active_group;
                            let t = self.groups[g].active_tab;
                            self.close_tab(g, t);
                            ui.close();
                        }
                        if menu_item(ui, "Exit", "") {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    });

                    ui.menu_button("Edit", |ui| {
                        let mut edit_touched = false;
                        if menu_item(ui, "Undo", "Ctrl+Z") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.undo();
                                edit_touched = true;
                            }
                            ui.close();
                        }
                        if menu_item(ui, "Redo", "Ctrl+Y") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.redo();
                                edit_touched = true;
                            }
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Cut", "Ctrl+X") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                ctx.copy_text(buffer.selected_text());
                                if buffer.has_non_empty_selection() {
                                    buffer.delete();
                                } else {
                                    buffer.delete_lines();
                                }
                                edit_touched = true;
                            }
                            ui.close();
                        }
                        if menu_item(ui, "Copy", "Ctrl+C") {
                            if let Some(TabKind::Code { buffer, .. }) =
                                self.groups[self.active_group].active().map(|t| &t.kind)
                            {
                                ctx.copy_text(buffer.selected_text());
                            }
                            self.request_focus_active_editor();
                            ui.close();
                        }
                        if menu_item(ui, "Paste", "Ctrl+V") {
                            if let Some(txt) = read_clipboard_text()
                                && let Some(TabKind::Code { buffer, .. }) = self.groups
                                    [self.active_group]
                                    .active_mut()
                                    .map(|t| &mut t.kind)
                            {
                                buffer.insert_text(&txt, false);
                                edit_touched = true;
                            }
                            ui.close();
                        }
                        if edit_touched {
                            self.request_focus_active_editor();
                            self.validate_diagnostics();
                        }
                        ui.separator();
                        if menu_item(ui, "Find", "Ctrl+F") {
                            self.run_command(&ctx, "edit.find");
                            ui.close();
                        }
                        if menu_item(ui, "Replace", "Ctrl+H") {
                            self.run_command(&ctx, "edit.replace");
                            ui.close();
                        }
                        if menu_item(ui, "Toggle Line Comment", "Ctrl+/") {
                            self.run_command(&ctx, "edit.comment");
                            ui.close();
                        }
                    });

                    ui.menu_button("Selection", |ui| {
                        let mut sel_touched = false;
                        if menu_item(ui, "Select All", "Ctrl+A") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.select_all();
                                sel_touched = true;
                            }
                            ui.close();
                        }
                        if menu_item(ui, "Add Next Occurrence", "Ctrl+D") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.add_next_occurrence();
                                sel_touched = true;
                            }
                            ui.close();
                        }
                        if menu_item(ui, "Copy Line Down", "Shift+Alt+Down") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.duplicate_lines_down();
                                sel_touched = true;
                            }
                            ui.close();
                        }
                        if menu_item(ui, "Move Line Up", "Alt+Up") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.move_lines_up();
                                sel_touched = true;
                            }
                            ui.close();
                        }
                        if menu_item(ui, "Move Line Down", "Alt+Down") {
                            if let Some(TabKind::Code { buffer, .. }) = self.groups
                                [self.active_group]
                                .active_mut()
                                .map(|t| &mut t.kind)
                            {
                                buffer.move_lines_down();
                                sel_touched = true;
                            }
                            ui.close();
                        }
                        if sel_touched {
                            self.request_focus_active_editor();
                            self.validate_diagnostics();
                        }
                    });

                    ui.menu_button("View", |ui| {
                        if menu_item(ui, "Command Palette...", "Ctrl+Shift+P") {
                            self.palette.open(PaletteMode::CommandPalette);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Explorer", "Ctrl+Shift+E") {
                            self.run_command(&ctx, "view.explorer");
                            ui.close();
                        }
                        if menu_item(ui, "Search", "Ctrl+Shift+F") {
                            self.run_command(&ctx, "view.search");
                            ui.close();
                        }
                        if menu_item(ui, "Source Control", "Ctrl+Shift+G") {
                            self.run_command(&ctx, "view.git");
                            ui.close();
                        }
                        if menu_item(ui, "Run and Debug", "Ctrl+Shift+D") {
                            self.run_command(&ctx, "view.run");
                            ui.close();
                        }
                        if menu_item(ui, "Themes & Extensions", "Ctrl+Shift+X") {
                            self.run_command(&ctx, "view.extensions");
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Toggle Primary Side Bar", "Ctrl+B") {
                            self.run_command(&ctx, "view.toggle_sidebar");
                            ui.close();
                        }
                        if menu_item(ui, "Toggle Panel", "Ctrl+J") {
                            self.run_command(&ctx, "view.toggle_panel");
                            ui.close();
                        }
                        if menu_item(ui, "Split Editor Right", "Ctrl+\\") {
                            self.split_editor_right();
                            ui.close();
                        }
                        if menu_item(ui, "Toggle Minimap", "") {
                            self.run_command(&ctx, "view.minimap");
                            ui.close();
                        }
                        if menu_item(ui, "Toggle Render Whitespace", "") {
                            self.run_command(&ctx, "view.whitespace");
                            ui.close();
                        }
                    });

                    ui.menu_button("Go", |ui| {
                        if menu_item(ui, "Go to File...", "Ctrl+P") {
                            self.palette.open(PaletteMode::QuickOpen);
                            ui.close();
                        }
                        if menu_item(ui, "Go to Line/Column...", "Ctrl+G") {
                            self.palette.open(PaletteMode::GoToLine);
                            ui.close();
                        }
                    });

                    ui.menu_button("Run", |ui| {
                        if menu_item(ui, "Run Active File / Project", "F5") {
                            self.run_active_project(&ctx);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "Run Cargo Check", "") {
                            self.run_command(&ctx, "run.cargo_check");
                            ui.close();
                        }
                        if menu_item(ui, "Run Cargo Test", "") {
                            self.run_command(&ctx, "run.cargo_test");
                            ui.close();
                        }
                    });

                    ui.menu_button("Terminal", |ui| {
                        if menu_item(ui, "New Terminal", "Ctrl+Shift+`") {
                            self.run_command(&ctx, "terminal.new");
                            ui.close();
                        }
                        let secondary_label = if cfg!(windows) {
                            "New Command Prompt"
                        } else {
                            "New POSIX Shell (sh)"
                        };
                        if menu_item(ui, secondary_label, "") {
                            self.panel.active_tab = BottomTab::Terminal;
                            self.toggle_panel(Some(true));
                            self.terminal.new_session(
                                ShellKind::secondary_for_os(),
                                self.workspace_root.as_deref(),
                                ctx.clone(),
                            );
                            ui.close();
                        }
                        if menu_item(ui, "Toggle Terminal", "Ctrl+`") {
                            self.run_command(&ctx, "view.toggle_terminal");
                            ui.close();
                        }
                    });

                    ui.menu_button("Help", |ui| {
                        if menu_item(ui, "Welcome", "") {
                            self.open_welcome_tab();
                            ui.close();
                        }
                        if menu_item(ui, "Settings", "Ctrl+,") {
                            self.open_settings_tab();
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "About CowCode", "") {
                            self.notify("CowCode 0.2.0 — Fast Rust Code Editor");
                            ui.close();
                        }
                    });
                });

                // Center: Only show active filename (nothing else when on Welcome / no `- folder - CowCode` suffix)
                let title_area = Rect::from_min_max(
                    Pos2::new(left_rect.max.x + 10.0, rect.min.y),
                    Pos2::new(
                        (right_rect.min.x - 10.0).max(left_rect.max.x + 20.0),
                        rect.max.y,
                    ),
                );
                if title_area.width() > 70.0 {
                    let title = self.window_title_text();
                    if title.is_empty() {
                        self.title_bar_cache = None;
                    } else {
                        let title_g = if let Some((ref ct, tk, ref g)) = self.title_bar_cache
                            && ct == &title
                            && tk == self.theme.kind
                        {
                            Arc::clone(g)
                        } else {
                            let g = ui.painter().layout_no_wrap(
                                title.clone(),
                                FontId::new(12.5, FontFamily::Proportional),
                                self.theme.title_bar_fg,
                            );
                            self.title_bar_cache = Some((title, self.theme.kind, Arc::clone(&g)));
                            g
                        };
                        let half_w = title_g.size().x * 0.5;
                        let center_x = if rect.center().x - half_w >= title_area.min.x
                            && rect.center().x + half_w <= title_area.max.x
                        {
                            rect.center().x
                        } else {
                            title_area.center().x
                        };
                        ui.painter().with_clip_rect(title_area).galley(
                            Pos2::new(
                                (center_x - half_w).max(title_area.min.x),
                                title_area.center().y - title_g.size().y * 0.5,
                            ),
                            title_g,
                            self.theme.title_bar_fg,
                        );
                    }
                }

                // Right: Layout toggles + Windows Min/Max/Close
                let right_rect =
                    Rect::from_min_max(Pos2::new(rect.max.x - 245.0, rect.min.y), rect.max);
                let mut right_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::right_to_left(Align::Center)),
                );

                let (close_r, close_resp) =
                    right_ui.allocate_exact_size(vec2(46.0, bar_h), Sense::click());
                if close_resp.hovered() {
                    right_ui.painter().rect_filled(
                        close_r,
                        CornerRadius::ZERO,
                        Color32::from_rgb(0xE8, 0x11, 0x23),
                    );
                }
                right_ui.painter().text(
                    close_r.center(),
                    Align2::CENTER_CENTER,
                    codicon::CHROME_CLOSE.to_string(),
                    FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())),
                    if close_resp.hovered() {
                        Color32::WHITE
                    } else {
                        self.theme.title_bar_fg
                    },
                );
                if close_resp.on_hover_text("Close").clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }

                let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                let (max_r, max_resp) =
                    right_ui.allocate_exact_size(vec2(46.0, bar_h), Sense::click());
                if max_resp.hovered() {
                    right_ui.painter().rect_filled(
                        max_r,
                        CornerRadius::ZERO,
                        self.theme.list_hover_bg,
                    );
                }
                right_ui.painter().text(
                    max_r.center(),
                    Align2::CENTER_CENTER,
                    if is_max {
                        codicon::CHROME_RESTORE
                    } else {
                        codicon::CHROME_MAXIMIZE
                    }
                    .to_string(),
                    FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())),
                    self.theme.title_bar_fg,
                );
                if max_resp
                    .on_hover_text(if is_max { "Restore Down" } else { "Maximize" })
                    .clicked()
                {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                }

                let (min_r, min_resp) =
                    right_ui.allocate_exact_size(vec2(46.0, bar_h), Sense::click());
                if min_resp.hovered() {
                    right_ui.painter().rect_filled(
                        min_r,
                        CornerRadius::ZERO,
                        self.theme.list_hover_bg,
                    );
                }
                right_ui.painter().text(
                    min_r.center(),
                    Align2::CENTER_CENTER,
                    codicon::CHROME_MINIMIZE.to_string(),
                    FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())),
                    self.theme.title_bar_fg,
                );
                if min_resp.on_hover_text("Minimize").clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }

                right_ui.add_space(6.0);
                if title_toggle_btn(
                    &mut right_ui,
                    &self.theme,
                    codicon::LAYOUT_SIDEBAR_RIGHT,
                    self.settings.panel_visible,
                    "Toggle Right Panel (Ctrl+J)",
                ) {
                    self.run_command(&ctx, "view.toggle_panel");
                }
                if title_toggle_btn(
                    &mut right_ui,
                    &self.theme,
                    codicon::LAYOUT_SIDEBAR_LEFT,
                    self.settings.sidebar_visible,
                    "Toggle Primary Side Bar (Ctrl+B)",
                ) {
                    self.run_command(&ctx, "view.toggle_sidebar");
                }
            });
    }

    fn show_status_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let bar_h = 24.0;
        let frame = egui::Frame::new()
            .fill(self.theme.status_bar_bg)
            .inner_margin(egui::Margin::ZERO);

        egui::Panel::bottom("cowcode_status_bar")
            .exact_size(bar_h)
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                ui.painter().hline(
                    rect.min.x..=rect.max.x,
                    rect.min.y,
                    Stroke::new(1.0, self.theme.status_bar_border),
                );

                // Far-left CowCode accent badge
                let remote_rect = Rect::from_min_size(rect.min, vec2(36.0, bar_h));
                let rem_resp =
                    ui.interact(remote_rect, Id::unique("status_remote"), Sense::click());
                let (rem_hov, rem_prs) = tactile_button_state(ui, &rem_resp);
                let rem_bg = self
                    .theme
                    .status_bar_remote_bg
                    .lerp_to_gamma(self.theme.button_hover_bg, rem_hov * 0.7)
                    .lerp_to_gamma(self.theme.pressed_accent_bg(), rem_prs);
                ui.painter()
                    .rect_filled(remote_rect, CornerRadius::ZERO, rem_bg);
                ui.painter().text(
                    remote_rect.center() + vec2(0.0, 0.7 * rem_prs),
                    Align2::CENTER_CENTER,
                    codicon::SPARKLE.to_string(),
                    FontId::new(13.5, FontFamily::Name(FONT_CODICON.into())),
                    self.theme.status_bar_remote_fg,
                );
                if rem_resp
                    .on_hover_text("CowCode Command Palette (Ctrl+Shift+P)")
                    .clicked_by(egui::PointerButton::Primary)
                {
                    self.palette.open(PaletteMode::CommandPalette);
                }

                // Left status items
                let left_rect = Rect::from_min_max(
                    Pos2::new(remote_rect.max.x + 6.0, rect.min.y),
                    Pos2::new(rect.center().x + 60.0, rect.max.y),
                );
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(egui::Layout::left_to_right(Align::Center)),
                );

                if self.git.is_repo && !self.git.branch.is_empty() {
                    let branch_txt = format!("{}  {}", codicon::SOURCE_CONTROL, self.git.branch);
                    if status_item_btn(
                        &mut left_ui,
                        &self.theme,
                        &branch_txt,
                        "Source Control Branch (Click to Refresh)",
                    ) {
                        self.git
                            .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                    }
                }

                let (errs, warns) = self.panel.error_warning_counts();
                let diag_txt = format!(
                    "{} {}  {} {}",
                    codicon::ERROR,
                    errs,
                    codicon::WARNING,
                    warns
                );
                if status_item_btn(&mut left_ui, &self.theme, &diag_txt, "Problems") {
                    self.panel.active_tab = BottomTab::Problems;
                    self.toggle_panel(Some(true));
                }

                if self.panel.checking_cargo {
                    left_ui.label(
                        RichText::new(format!("{} cargo check...", codicon::SYNC))
                            .size(11.5)
                            .color(self.theme.status_bar_fg),
                    );
                }

                // Right status items (`right_to_left`: Notification Bell, Live Date & Time, Language, EOL, Encoding, Indent, Ln/Col)
                let right_rect = Rect::from_min_max(
                    Pos2::new((rect.center().x - 80.0).max(left_rect.max.x), rect.min.y),
                    Pos2::new(rect.max.x - 4.0, rect.max.y),
                );
                let mut right_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::right_to_left(Align::Center)),
                );

                let unread = self.notifications.iter().filter(|n| !n.read).count();
                let bell_icon = if self.dnd_mode {
                    codicon::BELL_SLASH
                } else if unread > 0 || !self.toasts.is_empty() {
                    codicon::BELL_DOT
                } else {
                    codicon::BELL
                };
                let bell_label = if unread > 0 {
                    format!("{bell_icon} {unread}")
                } else {
                    bell_icon.to_string()
                };
                let bell_tip = if self.dnd_mode {
                    "Notifications (Do Not Disturb)"
                } else if unread > 0 {
                    "Notifications (Unread)"
                } else {
                    "Notifications"
                };
                if status_item_btn(&mut right_ui, &self.theme, &bell_label, bell_tip) {
                    self.notifications_open = !self.notifications_open;
                    if self.notifications_open {
                        self.toasts.clear();
                        for n in &mut self.notifications {
                            n.read = true;
                        }
                    }
                }

                let (clock_full, _, ms_next) = local_datetime_and_next_ms();
                if !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
                    ctx.request_repaint_after(Duration::from_millis(ms_next));
                }
                if status_item_btn(
                    &mut right_ui,
                    &self.theme,
                    &clock_full,
                    &format!("Local Time: {clock_full} (Click to copy)"),
                ) {
                    ctx.copy_text(clock_full.clone());
                    self.notify(format!("Copied timestamp: {clock_full}"));
                }

                let active_info =
                    self.groups[self.active_group]
                        .active()
                        .and_then(|t| match &t.kind {
                            TabKind::Code { buffer, editor } => {
                                let p = buffer.primary_cursor().head;
                                let vis_col =
                                    buffer.line_char_col_to_visual(p.line, p.col, editor.tab_size);
                                let lang = self.syntax.language_name(buffer.path.as_deref());
                                let indent = if editor.insert_spaces {
                                    format!("Spaces: {}", editor.tab_size)
                                } else {
                                    format!("Tab Size: {}", editor.tab_size)
                                };
                                Some((
                                    p.line + 1,
                                    vis_col + 1,
                                    indent,
                                    buffer.line_ending.label(),
                                    lang,
                                ))
                            }
                            _ => None,
                        });

                if let Some((ln, col, indent, eol, lang)) = active_info {
                    status_item_btn(&mut right_ui, &self.theme, lang, "Language Mode");
                    if status_item_btn(
                        &mut right_ui,
                        &self.theme,
                        eol,
                        "Click to Toggle Line Ending (LF / CRLF)",
                    ) && let Some(TabKind::Code { buffer, .. }) = self.groups[self.active_group]
                        .active_mut()
                        .map(|t| &mut t.kind)
                    {
                        buffer.line_ending =
                            if buffer.line_ending == crate::editor::LineEnding::Crlf {
                                crate::editor::LineEnding::Lf
                            } else {
                                crate::editor::LineEnding::Crlf
                            };
                        buffer.dirty = true;
                    }
                    status_item_btn(&mut right_ui, &self.theme, "UTF-8", "Encoding");
                    if status_item_btn(&mut right_ui, &self.theme, &indent, "Indentation") {
                        self.settings.insert_spaces = !self.settings.insert_spaces;
                        self.sync_editor_settings(&ctx);
                    }
                    if status_item_btn(
                        &mut right_ui,
                        &self.theme,
                        &format!("Ln {ln}, Col {col}"),
                        "Go to Line/Column (Ctrl+G)",
                    ) {
                        self.palette.open(PaletteMode::GoToLine);
                    }
                }
            });
    }

    fn show_activity_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let frame = egui::Frame::new()
            .fill(self.theme.activity_bar_bg)
            .inner_margin(egui::Margin::ZERO);

        egui::Panel::left("cowcode_activity_bar")
            .exact_size(50.0)
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                ui.painter().vline(
                    rect.max.x,
                    rect.min.y..=rect.max.y,
                    Stroke::new(1.0, self.theme.activity_bar_border),
                );

                ui.vertical(|ui| {
                    let top_items = [
                        (
                            SidebarView::Explorer,
                            codicon::FILES,
                            "Explorer (Ctrl+Shift+E)",
                            0usize,
                        ),
                        (
                            SidebarView::Search,
                            codicon::SEARCH,
                            "Search (Ctrl+Shift+F)",
                            0usize,
                        ),
                        (
                            SidebarView::SourceControl,
                            codicon::SOURCE_CONTROL,
                            "Source Control (Ctrl+Shift+G)",
                            self.git.change_count(),
                        ),
                        (
                            SidebarView::RunDebug,
                            codicon::DEBUG_ALT,
                            "Run and Debug (Ctrl+Shift+D)",
                            0usize,
                        ),
                        (
                            SidebarView::Extensions,
                            codicon::EXTENSIONS,
                            "Themes & Extensions (Ctrl+Shift+X)",
                            0usize,
                        ),
                    ];

                    for (view, glyph, tip, badge) in top_items {
                        let active = self.settings.sidebar_visible && self.sidebar_view == view;
                        let (r, resp) = ui.allocate_exact_size(vec2(50.0, 48.0), Sense::click());
                        let pill = r.shrink2(vec2(7.0, 5.0));
                        let (hover_t, press_t) = tactile_button_state(ui, &resp);
                        let pill_draw = tactile_rect(pill, press_t);
                        if active {
                            paint_liquid_glass_panel(
                                ui.painter(),
                                pill_draw,
                                CornerRadius::same(10),
                                self.theme.glass_pill_bg,
                                &self.theme,
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(r.min.x + 2.0, r.center().y - 12.0),
                                    vec2(3.0, 24.0),
                                ),
                                CornerRadius::same(3),
                                self.theme.activity_bar_active_border,
                            );
                        } else if hover_t > 0.02 || press_t > 0.02 {
                            let bg = self
                                .theme
                                .list_hover_bg
                                .lerp_to_gamma(self.theme.pressed_secondary_bg(), press_t)
                                .gamma_multiply(hover_t.max(press_t));
                            ui.painter()
                                .rect_filled(pill_draw, CornerRadius::same(10), bg);
                        }

                        let fg = if active || hover_t > 0.2 || press_t > 0.2 {
                            self.theme.activity_bar_fg
                        } else {
                            self.theme.activity_bar_inactive_fg
                        };
                        ui.painter().text(
                            pill_draw.center(),
                            Align2::CENTER_CENTER,
                            glyph.to_string(),
                            FontId::new(21.0, FontFamily::Name(FONT_CODICON.into())),
                            fg,
                        );
                        if badge > 0 {
                            let b_rect = Rect::from_center_size(
                                Pos2::new(r.max.x - 12.0, r.max.y - 13.0),
                                vec2(17.0, 17.0),
                            );
                            ui.painter().rect_filled(
                                b_rect,
                                CornerRadius::same(9),
                                self.theme.activity_bar_badge_bg,
                            );
                            ui.painter().text(
                                b_rect.center(),
                                Align2::CENTER_CENTER,
                                format!("{}", badge.min(99)),
                                FontId::new(10.0, FontFamily::Proportional),
                                self.theme.activity_bar_badge_fg,
                            );
                        }
                        if resp.on_hover_text(tip).clicked() {
                            if active {
                                self.toggle_sidebar(Some(false));
                            } else {
                                self.sidebar_view = view;
                                if view == SidebarView::Search {
                                    self.search.focus_query = true;
                                } else if view == SidebarView::Extensions
                                    && self.installed_extensions_cache.is_none()
                                {
                                    self.installed_extensions_cache =
                                        Some(scan_local_vscode_extensions());
                                }
                                self.toggle_sidebar(Some(true));
                            }
                        }
                    }

                    let bottom_h = 104.0;
                    let avail_h = ui.available_height();
                    if avail_h > bottom_h {
                        ui.add_space(avail_h - bottom_h);
                    }

                    let (acc_r, acc_resp) =
                        ui.allocate_exact_size(vec2(50.0, 44.0), Sense::click());
                    ui.painter().text(
                        acc_r.center(),
                        Align2::CENTER_CENTER,
                        codicon::ACCOUNT.to_string(),
                        FontId::new(20.0, FontFamily::Name(FONT_CODICON.into())),
                        if acc_resp.hovered() {
                            self.theme.activity_bar_fg
                        } else {
                            self.theme.activity_bar_inactive_fg
                        },
                    );
                    egui::Popup::menu(&acc_resp).show(|ui| {
                        ui.label(RichText::new("CowCode Profile").strong());
                        ui.separator();
                        if ui.button("Open Settings...").clicked() {
                            self.open_settings_tab();
                            ui.close();
                        }
                    });

                    let (gear_r, gear_resp) =
                        ui.allocate_exact_size(vec2(50.0, 48.0), Sense::click());
                    ui.painter().text(
                        gear_r.center(),
                        Align2::CENTER_CENTER,
                        codicon::SETTINGS_GEAR.to_string(),
                        FontId::new(21.0, FontFamily::Name(FONT_CODICON.into())),
                        if gear_resp.hovered() {
                            self.theme.activity_bar_fg
                        } else {
                            self.theme.activity_bar_inactive_fg
                        },
                    );
                    egui::Popup::menu(&gear_resp).show(|ui| {
                        if menu_item(ui, "Command Palette...", "Ctrl+Shift+P") {
                            self.palette.open(PaletteMode::CommandPalette);
                            ui.close();
                        }
                        if menu_item(ui, "Settings", "Ctrl+,") {
                            self.open_settings_tab();
                            ui.close();
                        }
                        ui.menu_button("Color Theme", |ui| {
                            for kind in VsThemeKind::ALL {
                                if ui
                                    .selectable_label(self.theme.kind == kind, kind.name())
                                    .clicked()
                                {
                                    self.set_theme(&ctx, kind);
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            });
    }

    fn show_sidebar(&mut self, ui: &mut Ui) {
        let dt = ui.input(|i| i.stable_dt);
        if self.settings.smooth_animations {
            if self.sidebar_anim.step(dt) {
                ui.ctx().request_repaint();
            }
        } else {
            let target = if self.settings.sidebar_visible {
                self.sidebar_width_target
            } else {
                0.0
            };
            self.sidebar_anim.snap_to(target);
        }

        let w = self.sidebar_anim.value;
        if w < 2.0 {
            return;
        }
        let ctx = ui.ctx().clone();
        let frame = egui::Frame::new()
            .fill(self.theme.side_bar_bg)
            .inner_margin(egui::Margin::ZERO);

        let is_animating = !self.sidebar_anim.settled;
        let mut panel = egui::Panel::left("cowcode_primary_sidebar")
            .show_separator_line(true)
            .frame(frame);
        panel = if is_animating {
            panel.exact_size(w)
        } else {
            panel
                .default_size(self.sidebar_width_target)
                .size_range(160.0..=520.0)
                .resizable(true)
        };

        let resp = panel.show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            ui.set_clip_rect(rect);
            ui.painter().vline(
                rect.max.x,
                rect.min.y..=rect.max.y,
                Stroke::new(1.0, self.theme.side_bar_border),
            );

            match self.sidebar_view {
                SidebarView::Explorer => {
                    let open_refs: Vec<OpenEditorRef> = self
                        .groups
                        .get(self.active_group)
                        .map(|grp| {
                            grp.tabs
                                .iter()
                                .enumerate()
                                .map(|(i, t)| OpenEditorRef {
                                    tab_index: i,
                                    title: t.title(),
                                    path: t.path().map(|p| p.to_path_buf()),
                                    dirty: t.is_dirty(),
                                    is_active: i == grp.active_tab,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let active_file = self.groups[self.active_group]
                        .active()
                        .and_then(|t| t.path())
                        .map(|p| p.to_path_buf());

                    match self.explorer.show(
                        ui,
                        &self.theme,
                        &open_refs,
                        &self.git.status_map,
                        active_file.as_deref(),
                    ) {
                        ExplorerAction::OpenFolderDialog => self.open_folder_dialog(&ctx),
                        ExplorerAction::OpenFile(p) => self.open_file(&p),
                        ExplorerAction::SelectOpenTab(idx) => {
                            if idx < self.groups[self.active_group].tabs.len() {
                                self.groups[self.active_group].active_tab = idx;
                                self.trim_inactive_tab_caches();
                                self.request_focus_active_editor();
                            }
                        }
                        ExplorerAction::CloseOpenTab(idx) => self.close_tab(self.active_group, idx),
                        ExplorerAction::Refresh => {
                            self.explorer.refresh(ctx.clone());
                            self.git
                                .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                        }
                        ExplorerAction::FileCreated(p) => {
                            self.explorer.refresh(ctx.clone());
                            self.open_file(&p);
                            self.git
                                .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                        }
                        ExplorerAction::FileRenamed { old, new } => {
                            for grp in &mut self.groups {
                                for tab in &mut grp.tabs {
                                    if let TabKind::Code { buffer, editor } = &mut tab.kind
                                        && buffer.path.as_deref() == Some(old.as_path())
                                    {
                                        buffer.path = Some(new.clone());
                                        buffer.title = new
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("file")
                                            .to_string();
                                        editor.invalidate_visual_caches();
                                    }
                                }
                            }
                            self.explorer.refresh(ctx.clone());
                            self.git
                                .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                        }
                        ExplorerAction::FileDeleted(p) => {
                            for grp in &mut self.groups {
                                grp.tabs.retain(|t| t.path() != Some(p.as_path()));
                                if grp.active_tab >= grp.tabs.len() {
                                    grp.active_tab = grp.tabs.len().saturating_sub(1);
                                }
                            }
                            self.explorer.refresh(ctx.clone());
                            self.git
                                .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                        }
                        ExplorerAction::None => {}
                    }
                }
                SidebarView::Search => {
                    match self
                        .search
                        .show(ui, &self.theme, self.workspace_root.as_deref())
                    {
                        SearchAction::OpenMatch { path, line, col } => {
                            self.open_file_at(&path, line, col);
                        }
                        SearchAction::ReplacedFiles(paths) => {
                            let mut reloaded = 0usize;
                            for grp in &mut self.groups {
                                for tab in &mut grp.tabs {
                                    if let TabKind::Code { buffer, editor } = &mut tab.kind
                                        && let Some(p) = &buffer.path
                                        && !buffer.dirty
                                        && paths.iter().any(|mp| mp == p)
                                        && buffer.reload_from_disk().is_ok()
                                    {
                                        editor.invalidate_visual_caches();
                                        reloaded += 1;
                                    }
                                }
                            }
                            self.validate_diagnostics();
                            self.git
                                .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
                            let msg = if reloaded > 0 {
                                format!(
                                    "Replaced in {} files (reloaded {reloaded} open).",
                                    paths.len()
                                )
                            } else {
                                format!("Replaced across {} files.", paths.len())
                            };
                            self.notify(msg);
                        }
                        SearchAction::None => {}
                    }
                }
                SidebarView::SourceControl => {
                    match self
                        .git
                        .show(ui, &self.theme, self.workspace_root.as_deref())
                    {
                        GitAction::OpenDiff(diff) => self.open_diff_tab(diff),
                        GitAction::OpenFile(p) => self.open_file(&p),
                        GitAction::Notify(msg) => self.notify(msg),
                        GitAction::None => {}
                    }
                }
                SidebarView::RunDebug => {
                    self.show_run_sidebar(ui, &ctx);
                }
                SidebarView::Extensions => {
                    self.show_extensions_sidebar(ui, &ctx);
                }
            }
        });

        if !is_animating && self.settings.sidebar_visible {
            let cur_w = resp.response.rect.width();
            if cur_w >= 160.0 {
                self.sidebar_width_target = cur_w;
                self.sidebar_anim.snap_to(cur_w);
            }
        }
    }

    fn show_run_sidebar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("RUN AND DEBUG")
                    .size(11.0)
                    .color(self.theme.side_bar_title_fg),
            );
        });
        ui.add_space(10.0);

        ScrollArea::vertical()
            .id_salt("run_sidebar_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 4))
                    .show(ui, |ui| {
                        let run_w = ui.available_width().max(120.0);
                        let run_label = if self.cpp.building {
                            format!("{}  Building...", codicon::SYNC)
                        } else {
                            format!("{}  Run Active File (F5)", codicon::PLAY)
                        };
                        if tactile_pill_button(
                            ui,
                            &self.theme,
                            vec2(run_w, 30.0),
                            7,
                            true,
                            &run_label,
                            FontId::new(12.5, FontFamily::Proportional),
                            self.cpp.building,
                            None,
                        )
                        .clicked()
                        {
                            self.run_active_project(ctx);
                        }

                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("WORKSPACE TASKS")
                                .size(11.0)
                                .color(self.theme.muted_fg),
                        );
                        ui.add_space(6.0);

                        for (label, cmd) in [
                            ("Cargo: Check (Diagnostics)", "cargo check"),
                            ("Cargo: Build (Debug)", "cargo build"),
                            ("Cargo: Test", "cargo test"),
                            ("Cargo: Build Release", "cargo build --release"),
                        ] {
                            let task_w = ui.available_width().max(120.0);
                            if tactile_pill_button(
                                ui,
                                &self.theme,
                                vec2(task_w, 26.0),
                                7,
                                false,
                                &format!("{}  {label}", codicon::TERMINAL),
                                FontId::new(12.0, FontFamily::Proportional),
                                false,
                                None,
                            )
                            .clicked()
                            {
                                if cmd == "cargo check" {
                                    self.run_command(ctx, "run.cargo_check");
                                } else {
                                    self.panel.active_tab = BottomTab::Terminal;
                                    self.toggle_panel(Some(true));
                                    self.terminal.run_command_in_active(
                                        cmd,
                                        self.workspace_root.as_deref(),
                                        ctx.clone(),
                                    );
                                }
                            }
                            ui.add_space(4.0);
                        }

                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("CUSTOM COMMAND")
                                .size(11.0)
                                .color(self.theme.muted_fg),
                        );
                        ui.add_space(4.0);
                        ui.add_sized(
                            vec2(ui.available_width(), 26.0),
                            egui::TextEdit::singleline(&mut self.run_custom_cmd),
                        );
                        ui.add_space(6.0);
                        let custom_w = ui.available_width().max(120.0);
                        if tactile_pill_button(
                            ui,
                            &self.theme,
                            vec2(custom_w, 28.0),
                            7,
                            true,
                            "Run in Terminal",
                            FontId::new(12.5, FontFamily::Proportional),
                            false,
                            None,
                        )
                        .clicked()
                            && !self.run_custom_cmd.trim().is_empty()
                        {
                            let c = self.run_custom_cmd.clone();
                            self.panel.active_tab = BottomTab::Terminal;
                            self.toggle_panel(Some(true));
                            self.terminal.run_command_in_active(
                                &c,
                                self.workspace_root.as_deref(),
                                ctx.clone(),
                            );
                        }
                    });
            });
    }

    fn show_extensions_sidebar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("THEMES & EXTENSIONS")
                    .size(11.0)
                    .color(self.theme.side_bar_title_fg),
            );
        });
        ui.add_space(8.0);

        ScrollArea::vertical()
            .id_salt("ext_sidebar_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 4))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("COLOR THEMES")
                                .size(11.0)
                                .color(self.theme.muted_fg),
                        );
                        ui.add_space(4.0);
                        for kind in VsThemeKind::ALL {
                            let selected = self.theme.kind == kind;
                            if ui
                                .selectable_label(selected, RichText::new(kind.name()).size(12.5))
                                .clicked()
                            {
                                self.set_theme(ctx, kind);
                            }
                        }

                        ui.add_space(14.0);
                        let exts = self
                            .installed_extensions_cache
                            .get_or_insert_with(scan_local_vscode_extensions);
                        ui.label(
                            RichText::new(format!("LOCAL EXTENSIONS ({})", exts.len()))
                                .size(11.0)
                                .color(self.theme.muted_fg),
                        );
                        ui.add_space(6.0);
                        if exts.is_empty() {
                            ui.label(
                                RichText::new("Syntax highlighting, file icons, terminal, search, git, and native compilation are built in.")
                                    .size(12.0)
                                    .color(self.theme.muted_fg),
                            );
                        } else {
                            for (name, ver) in exts.iter().take(60) {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(codicon::EXTENSIONS)
                                            .font(FontId::new(
                                                13.0,
                                                FontFamily::Name(FONT_CODICON.into()),
                                            ))
                                            .color(self.theme.accent),
                                    );
                                    ui.label(
                                        RichText::new(name)
                                            .size(12.0)
                                            .color(self.theme.side_bar_fg),
                                    );
                                    ui.label(
                                        RichText::new(ver).size(11.0).color(self.theme.muted_fg),
                                    );
                                });
                            }
                        }
                    });
            });
    }

    fn show_bottom_panel(&mut self, ui: &mut Ui) {
        let screen_w = ui.ctx().content_rect().width().max(740.0);
        let sidebar_used = 50.0 + self.sidebar_anim.value;
        let max_panel_w = (screen_w - sidebar_used - 240.0)
            .max(280.0)
            .min(screen_w * 0.65);
        let min_panel_w = 260.0f32.min(max_panel_w);
        let max_expanded_w = (screen_w * 0.56).clamp(min_panel_w, max_panel_w);
        self.panel_width_target = self.panel_width_target.clamp(min_panel_w, max_panel_w);

        let dt = ui.input(|i| i.stable_dt);
        if self.settings.smooth_animations {
            if self.panel_anim.step(dt) {
                ui.ctx().request_repaint();
            }
        } else {
            let target = if self.settings.panel_visible {
                if self.panel.maximized {
                    max_expanded_w
                } else {
                    self.panel_width_target
                }
            } else {
                0.0
            };
            self.panel_anim.snap_to(target);
        }

        let w = self.panel_anim.value;
        if w < 2.0 {
            return;
        }
        let ctx = ui.ctx().clone();
        let active_is_cpp = self.active_is_cpp();
        let frame = egui::Frame::new()
            .fill(self.theme.panel_bg)
            .inner_margin(egui::Margin::ZERO);

        let is_animating = !self.panel_anim.settled;
        let mut panel = egui::Panel::right("cowcode_right_panel")
            .show_separator_line(true)
            .frame(frame);
        panel = if is_animating || self.panel.maximized {
            panel.exact_size(w.clamp(2.0, max_panel_w))
        } else {
            panel
                .default_size(self.panel_width_target)
                .size_range(min_panel_w..=max_panel_w)
                .resizable(true)
        };

        let resp = panel.show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            ui.set_clip_rect(rect);
            ui.painter().vline(
                rect.min.x,
                rect.min.y..=rect.max.y,
                Stroke::new(1.0, self.theme.panel_border),
            );
            match self.panel.show(
                ui,
                &self.theme,
                &mut self.terminal,
                self.settings.font_size,
                self.workspace_root.as_deref(),
                active_is_cpp,
                !is_animating && self.settings.panel_visible,
            ) {
                PanelAction::ClosePanel => self.toggle_panel(Some(false)),
                PanelAction::ToggleMaximize => {
                    self.panel.maximized = !self.panel.maximized;
                    self.toggle_panel(Some(true));
                }
                PanelAction::JumpToDiagnostic { path, line, col } => {
                    self.open_file_at(&path, line, col);
                }
                PanelAction::RequestCppCheck => {
                    self.run_cpp_check_active(&ctx);
                }
                PanelAction::None => {}
            }
        });

        if !is_animating && self.settings.panel_visible && !self.panel.maximized {
            let cur_w = resp.response.rect.width();
            if cur_w >= min_panel_w {
                self.panel_width_target = cur_w.clamp(min_panel_w, max_panel_w);
                self.panel_anim.snap_to(self.panel_width_target);
            }
        }
    }

    fn show_editor_groups(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let avail = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(avail, CornerRadius::ZERO, self.theme.editor_bg);

        if self.groups.len() <= 1 {
            self.render_single_group(ui, 0, avail, &ctx);
        } else {
            let split_x = (avail.min.x + avail.width() * self.split_ratio)
                .clamp(avail.min.x + 180.0, avail.max.x - 180.0);
            let left_rect = Rect::from_min_max(avail.min, Pos2::new(split_x - 2.0, avail.max.y));
            let div_rect = Rect::from_min_max(
                Pos2::new(split_x - 2.0, avail.min.y),
                Pos2::new(split_x + 2.0, avail.max.y),
            );
            let right_rect = Rect::from_min_max(Pos2::new(split_x + 2.0, avail.min.y), avail.max);

            self.render_single_group(ui, 0, left_rect, &ctx);
            self.render_single_group(ui, 1, right_rect, &ctx);

            ui.painter().vline(
                split_x,
                avail.min.y..=avail.max.y,
                Stroke::new(1.0, self.theme.tab_border),
            );
            let div_resp = ui.interact(div_rect, Id::unique("split_divider"), Sense::drag());
            if div_resp.hovered() || div_resp.dragged() {
                ui.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if div_resp.dragged()
                && let Some(p) = ui.input(|i| i.pointer.latest_pos())
            {
                self.split_ratio = ((p.x - avail.min.x) / avail.width().max(1.0)).clamp(0.2, 0.8);
            }
        }
    }

    fn render_single_group(
        &mut self,
        ui: &mut Ui,
        group_idx: usize,
        group_rect: Rect,
        ctx: &egui::Context,
    ) {
        let mut group_ui = ui.new_child(egui::UiBuilder::new().max_rect(group_rect));
        group_ui.set_clip_rect(group_rect);

        if !self.palette.is_open()
            && group_ui.input(|i| i.pointer.any_pressed())
            && let Some(p) = group_ui.input(|i| i.pointer.interact_pos())
            && group_rect.contains(p)
        {
            self.active_group = group_idx;
        }

        let tab_h = 37.0;
        let has_tabs = !self.groups[group_idx].tabs.is_empty();

        if !has_tabs {
            self.render_empty_editor_background(&mut group_ui, group_rect);
            return;
        }

        let tab_bar_rect = Rect::from_min_size(group_rect.min, vec2(group_rect.width(), tab_h));
        group_ui
            .painter()
            .rect_filled(tab_bar_rect, CornerRadius::ZERO, self.theme.tab_strip_bg);
        group_ui.painter().hline(
            tab_bar_rect.min.x..=tab_bar_rect.max.x,
            tab_bar_rect.max.y,
            Stroke::new(1.0, self.theme.tab_strip_border),
        );

        let has_editor_actions = self.groups[group_idx]
            .tabs
            .iter()
            .any(|t| matches!(t.kind, TabKind::Code { .. } | TabKind::Diff(_)))
            || self.groups[group_idx].tabs.len() > 1;
        let show_run_pill = self.groups[group_idx].active().is_some_and(|t| {
            matches!(t.kind, TabKind::Code { .. })
                && t.path().is_none_or(|p| {
                    CppEngine::is_compilable_unit(p)
                        || matches!(
                            p.extension()
                                .and_then(|e| e.to_str())
                                .map(|s| s.to_ascii_lowercase())
                                .as_deref(),
                            Some(
                                "rs" | "py"
                                    | "pyw"
                                    | "js"
                                    | "mjs"
                                    | "cjs"
                                    | "ts"
                                    | "ps1"
                                    | "bat"
                                    | "cmd"
                                    | "sh"
                                    | "go"
                                    | "rb"
                                    | "lua"
                            )
                        )
                })
        });
        let run_pill_w = if self.cpp.building { 76.0 } else { 60.0 };
        let actions_w = match (show_run_pill, has_editor_actions) {
            (true, true) => 62.0 + run_pill_w,
            (true, false) => 10.0 + run_pill_w,
            (false, true) => 58.0,
            (false, false) => 4.0,
        };
        let tabs_scroll_rect = Rect::from_min_max(
            tab_bar_rect.min,
            Pos2::new(
                (tab_bar_rect.max.x - actions_w).max(tab_bar_rect.min.x + 60.0),
                tab_bar_rect.max.y,
            ),
        );

        let mut close_req: Option<usize> = None;
        let mut close_others_req: Option<usize> = None;
        let mut select_req: Option<usize> = None;
        let mut split_req = false;
        let mut close_all_req = false;
        let mut run_req = false;
        let mut new_tab_req = false;

        {
            let mut t_ui = group_ui.new_child(egui::UiBuilder::new().max_rect(tabs_scroll_rect));
            ScrollArea::horizontal()
                .id_salt(("tab_scroll", group_idx))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut t_ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        ui.add_space(4.0);
                        let active_tab = self.groups[group_idx].active_tab;
                        let is_focused_grp = self.active_group == group_idx;

                        for i in 0..self.groups[group_idx].tabs.len() {
                            let tab = &self.groups[group_idx].tabs[i];
                            let title = tab.title();
                            let dirty = tab.is_dirty();
                            let path_owned = tab.path().map(|p| p.to_path_buf());
                            let active = i == active_tab;

                            let text_col = if active {
                                self.theme.tab_active_fg
                            } else {
                                self.theme.tab_inactive_fg
                            };
                            let lbl_galley = ui.painter().layout_no_wrap(
                                title.clone(),
                                FontId::new(12.5, FontFamily::Proportional),
                                text_col,
                            );
                            let tab_w = (lbl_galley.size().x + 60.0).clamp(96.0, 230.0);
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(tab_w, tab_h - 4.0), Sense::click());
                            let pill_r = r.shrink2(vec2(1.0, 2.0));

                            if active {
                                paint_liquid_glass_panel(
                                    ui.painter(),
                                    pill_r,
                                    CornerRadius::same(8),
                                    self.theme.tab_active_bg,
                                    &self.theme,
                                );
                                let top_col = if is_focused_grp {
                                    self.theme.tab_active_border_top
                                } else {
                                    self.theme.tab_border
                                };
                                ui.painter().hline(
                                    (pill_r.min.x + 10.0)..=(pill_r.max.x - 10.0),
                                    pill_r.min.y + 1.5,
                                    Stroke::new(2.0, top_col),
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(
                                    pill_r,
                                    CornerRadius::same(8),
                                    self.theme.tab_hover_bg,
                                );
                            }

                            if let Some(p) = &path_owned {
                                let ic = file_icon(p, self.theme.is_light);
                                ui.painter().text(
                                    Pos2::new(pill_r.min.x + 11.0, pill_r.center().y),
                                    Align2::LEFT_CENTER,
                                    ic.glyph.to_string(),
                                    FontId::new(14.0, FontFamily::Name(ic.font.into())),
                                    ic.color,
                                );
                            } else {
                                let ic = match &tab.kind {
                                    TabKind::Welcome => codicon::HOME,
                                    TabKind::Settings { .. } => codicon::SETTINGS_GEAR,
                                    _ => codicon::FILE,
                                };
                                ui.painter().text(
                                    Pos2::new(pill_r.min.x + 11.0, pill_r.center().y),
                                    Align2::LEFT_CENTER,
                                    ic.to_string(),
                                    FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())),
                                    self.theme.accent,
                                );
                            }

                            let tab_clip = Rect::from_min_max(
                                Pos2::new(pill_r.min.x + 31.0, pill_r.min.y),
                                Pos2::new(
                                    (pill_r.max.x - 24.0).max(pill_r.min.x + 38.0),
                                    pill_r.max.y,
                                ),
                            );
                            ui.painter().with_clip_rect(tab_clip).galley(
                                Pos2::new(
                                    pill_r.min.x + 31.0,
                                    pill_r.center().y - lbl_galley.size().y * 0.5,
                                ),
                                lbl_galley,
                                text_col,
                            );

                            let close_r = Rect::from_center_size(
                                Pos2::new(pill_r.max.x - 14.0, pill_r.center().y),
                                vec2(18.0, 18.0),
                            );
                            let c_resp = ui.interact(
                                close_r,
                                ui.unique_id().with(("tab_close", group_idx, tab.id)),
                                Sense::click(),
                            );
                            if c_resp.hovered() {
                                ui.painter().rect_filled(
                                    close_r,
                                    CornerRadius::same(5),
                                    self.theme.list_hover_bg,
                                );
                            }
                            if dirty && !c_resp.hovered() {
                                ui.painter().text(
                                    close_r.center(),
                                    Align2::CENTER_CENTER,
                                    codicon::CIRCLE_FILLED.to_string(),
                                    FontId::new(10.0, FontFamily::Name(FONT_CODICON.into())),
                                    text_col,
                                );
                            } else if active || resp.hovered() || c_resp.hovered() {
                                ui.painter().text(
                                    close_r.center(),
                                    Align2::CENTER_CENTER,
                                    codicon::CLOSE.to_string(),
                                    FontId::new(12.0, FontFamily::Name(FONT_CODICON.into())),
                                    text_col,
                                );
                            }

                            if c_resp.clicked() || resp.middle_clicked() {
                                close_req = Some(i);
                            } else if resp.clicked() {
                                select_req = Some(i);
                            }

                            resp.context_menu(|ui| {
                                if ui.button("Close").clicked() {
                                    close_req = Some(i);
                                    ui.close();
                                }
                                if ui.button("Close Others").clicked() {
                                    close_others_req = Some(i);
                                    ui.close();
                                }
                                if ui.button("Split Right").clicked() {
                                    split_req = true;
                                    ui.close();
                                }
                                if let Some(p) = &path_owned
                                    && ui.button("Copy Path").clicked()
                                {
                                    ui.ctx().copy_text(p.to_string_lossy().into_owned());
                                    ui.close();
                                }
                            });
                        }

                        // Empty trailing strip click to create new file on double-click
                        let rem_w = ui.available_width().max(24.0);
                        let (_, empty_resp) =
                            ui.allocate_exact_size(vec2(rem_w, tab_h - 4.0), Sense::click());
                        if empty_resp.double_clicked() {
                            new_tab_req = true;
                        }
                    });
                });
        }

        // Right-side tab group action bar (Run pill + Split + Close All only on editor tabs)
        if has_editor_actions || show_run_pill {
            let right_act_rect = Rect::from_min_max(
                Pos2::new(tabs_scroll_rect.max.x, tab_bar_rect.min.y),
                tab_bar_rect.max,
            );
            let mut ra_ui = group_ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_act_rect)
                    .layout(egui::Layout::right_to_left(Align::Center)),
            );
            ra_ui.add_space(6.0);
            if has_editor_actions {
                if title_toggle_btn(
                    &mut ra_ui,
                    &self.theme,
                    codicon::CLOSE_ALL,
                    false,
                    "Close All in Group",
                ) {
                    close_all_req = true;
                }
                if title_toggle_btn(
                    &mut ra_ui,
                    &self.theme,
                    codicon::SPLIT_HORIZONTAL,
                    false,
                    "Split Editor Right (Ctrl+\\)",
                ) {
                    split_req = true;
                }
            }
            if show_run_pill {
                let building = self.cpp.building;
                let run_label = if building {
                    format!("{} Building", codicon::SYNC)
                } else {
                    format!("{} Run", codicon::PLAY)
                };
                if tactile_pill_button(
                    &mut ra_ui,
                    &self.theme,
                    vec2(run_pill_w, 24.0),
                    7,
                    true,
                    &run_label,
                    FontId::new(11.5, FontFamily::Proportional),
                    building,
                    Some("Run (F5)"),
                )
                .clicked()
                {
                    run_req = true;
                }
            }
        }

        if new_tab_req {
            self.active_group = group_idx;
            self.open_new_untitled();
        }
        if let Some(i) = select_req {
            self.groups[group_idx].active_tab = i;
            self.active_group = group_idx;
            self.trim_inactive_tab_caches();
            self.request_focus_active_editor();
        }
        if close_all_req {
            self.close_all_in_group(group_idx);
            return;
        } else if let Some(i) = close_req {
            self.close_tab(group_idx, i);
        } else if let Some(keep) = close_others_req {
            let kept = self.groups[group_idx].tabs.remove(keep);
            self.groups[group_idx].tabs = vec![kept];
            self.groups[group_idx].active_tab = 0;
        }
        if split_req {
            self.active_group = group_idx;
            self.split_editor_right();
        }
        if run_req {
            self.active_group = group_idx;
            self.run_active_project(ctx);
        }

        if group_idx >= self.groups.len() || self.groups[group_idx].tabs.is_empty() {
            return;
        }

        let active_path = self.groups[group_idx]
            .active()
            .and_then(|t| t.path())
            .map(|p| p.to_path_buf());
        let bc_h = if active_path.is_some() { 23.0 } else { 0.0 };
        if let Some(path) = &active_path {
            let bc_rect = Rect::from_min_size(
                Pos2::new(group_rect.min.x, tab_bar_rect.max.y),
                vec2(group_rect.width(), bc_h),
            );
            let cache_hit =
                self.groups[group_idx]
                    .bc_cache
                    .as_ref()
                    .is_some_and(|(cached_p, cached_ws, _)| {
                        cached_p == path && cached_ws.as_deref() == self.workspace_root.as_deref()
                    });
            if !cache_hit {
                let segs = breadcrumb_segments(path, self.workspace_root.as_deref());
                self.groups[group_idx].bc_cache =
                    Some((path.clone(), self.workspace_root.clone(), segs));
            }
            let parts = self.groups[group_idx]
                .bc_cache
                .as_ref()
                .map(|(_, _, segs)| segs.as_slice())
                .unwrap_or(&[]);
            render_breadcrumbs(&mut group_ui, group_idx, bc_rect, path, parts, &self.theme);
        }

        let body_rect = Rect::from_min_max(
            Pos2::new(group_rect.min.x, tab_bar_rect.max.y + bc_h),
            group_rect.max,
        );
        let mut body_ui = group_ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
        body_ui.set_clip_rect(body_rect);

        let is_focused_group = self.active_group == group_idx;
        let active_idx = self.groups[group_idx].active_tab;
        let tab_id = self.groups[group_idx].tabs[active_idx].id;

        let mut pending_cmd: Option<&'static str> = None;
        let mut pending_open_folder: Option<PathBuf> = None;
        let mut pending_settings_changed = false;
        let mut pending_editor_action = EditorAction::None;
        let modal_open = self.palette.is_open();

        let mut modified_cpp: Option<(PathBuf, u64)> = None;

        {
            let tab = &mut self.groups[group_idx].tabs[active_idx];
            match &mut tab.kind {
                TabKind::Welcome => {
                    let recents = self.settings.recent_folders.clone();
                    if let Some(act) = render_welcome_tab(&mut body_ui, &self.theme, &recents) {
                        match act {
                            WelcomeAction::NewFile => pending_cmd = Some("file.new_file"),
                            WelcomeAction::OpenFile => pending_cmd = Some("file.open_file"),
                            WelcomeAction::OpenFolder => pending_cmd = Some("file.open_folder"),
                            WelcomeAction::OpenRecent(p) => pending_open_folder = Some(p),
                            WelcomeAction::CommandPalette => {
                                self.palette.open(PaletteMode::CommandPalette);
                            }
                            WelcomeAction::Settings => pending_cmd = Some("prefs.settings"),
                        }
                    }
                }
                TabKind::Settings { search } => {
                    if render_settings_tab(&mut body_ui, &mut self.settings, search, &self.theme) {
                        pending_settings_changed = true;
                    }
                }
                TabKind::Diff(diff) => {
                    render_diff_tab(&mut body_ui, diff, &self.theme, self.settings.font_size);
                }
                TabKind::Code { buffer, editor } => {
                    let widget = EditorWidget {
                        id: Id::unique(("code_editor", group_idx, tab_id)),
                        buffer,
                        state: editor,
                        theme: &self.theme,
                        syntax: &self.syntax,
                        diagnostics: &self.panel.diagnostics,
                        is_focused_group,
                        workspace_words: &self.explorer.workspace_words,
                        modal_open,
                    };
                    pending_editor_action = widget.show(&mut body_ui);
                    if matches!(pending_editor_action, EditorAction::Modified) {
                        if let Some(p) = &buffer.path
                            && CppEngine::is_cpp_or_c(p)
                        {
                            modified_cpp = Some((p.clone(), buffer.version));
                        }
                        if self.settings.auto_save && buffer.path.is_some() {
                            let _ = buffer.save();
                        }
                    }
                }
            }
        }

        if let Some((p, ver)) = modified_cpp {
            self.pending_cpp_check = Some((p, ver, Instant::now()));
        }
        if pending_settings_changed {
            self.apply_theme_and_glass(ctx);
            self.sync_editor_settings(ctx);
        }
        if let Some(cmd) = pending_cmd {
            self.run_command(ctx, cmd);
        }
        if let Some(dir) = pending_open_folder {
            self.open_folder(dir, ctx);
        }
        match pending_editor_action {
            EditorAction::Modified => self.validate_diagnostics(),
            EditorAction::OpenCommandPalette => self.palette.open(PaletteMode::CommandPalette),
            EditorAction::FontSizeChanged(delta) => {
                self.settings.font_size =
                    (self.settings.font_size + delta as f32).clamp(10.0, 28.0);
                self.sync_editor_settings(ctx);
                self.settings.save();
            }
            EditorAction::None => {}
        }
    }

    fn render_empty_editor_background(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, self.theme.editor_bg);
        let center = rect.center();
        let logo_rect =
            Rect::from_center_size(Pos2::new(center.x, center.y - 84.0), vec2(84.0, 84.0));
        paint_cowcode_logo(ui, logo_rect, self.theme.muted_fg.gamma_multiply(0.22));

        let rows: [(&str, &[&str]); 5] = [
            ("Show All Commands", &["Ctrl", "Shift", "P"]),
            ("New Text File", &["Ctrl", "N"]),
            ("Go to File", &["Ctrl", "P"]),
            ("Open File", &["Ctrl", "O"]),
            ("Toggle Terminal", &["Ctrl", "`"]),
        ];
        for (i, (lbl, keys)) in rows.iter().enumerate() {
            let y = center.y + 4.0 + i as f32 * 28.0;
            ui.painter().text(
                Pos2::new(center.x - 14.0, y),
                Align2::RIGHT_CENTER,
                *lbl,
                FontId::new(12.5, FontFamily::Proportional),
                self.theme.muted_fg,
            );
            let mut kx = center.x + 12.0;
            let key_font = FontId::new(11.0, FontFamily::Monospace);
            for (k_idx, part) in keys.iter().enumerate() {
                if k_idx > 0 {
                    ui.painter().text(
                        Pos2::new(kx + 4.0, y),
                        Align2::CENTER_CENTER,
                        "+",
                        FontId::new(11.0, FontFamily::Proportional),
                        self.theme.muted_fg.gamma_multiply(0.7),
                    );
                    kx += 11.0;
                }
                let kw = (part.len() as f32 * 6.8 + 11.0).max(20.0);
                let kr = Rect::from_min_size(Pos2::new(kx, y - 10.0), vec2(kw, 20.0));
                ui.painter().rect(
                    kr,
                    CornerRadius::same(4),
                    self.theme.side_bar_bg,
                    Stroke::new(1.0, self.theme.tab_border),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    kr.center(),
                    Align2::CENTER_CENTER,
                    *part,
                    key_font.clone(),
                    self.theme.side_bar_fg.gamma_multiply(0.85),
                );
                kx += kw + 3.0;
            }
        }
    }

    fn show_notification_center(&mut self, ctx: &egui::Context) {
        if !self.notifications_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.notifications_open = false;
            return;
        }

        let screen = ctx.content_rect();
        let w = 368.0f32.min((screen.width() - 24.0).max(220.0));
        let max_list_h = 280.0f32.min((screen.height() * 0.48).max(120.0));
        let anchor_pos = Pos2::new(
            (screen.max.x - 10.0).max(w + 10.0),
            (screen.max.y - 30.0).max(100.0),
        );

        let mut remove_id: Option<u64> = None;
        let mut clear_all = false;
        let mut close_req = false;
        let mut toggle_dnd = false;

        egui::Area::new(Id::unique("cowcode_notification_center"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(anchor_pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(self.theme.glass_popup_bg)
                    .stroke(Stroke::new(1.0, self.theme.glass_rim))
                    .corner_radius(CornerRadius::same(11))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(140),
                    })
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(w - 20.0);
                        ui.horizontal(|ui| {
                            let hdr = if self.notifications.is_empty() {
                                "NO NEW NOTIFICATIONS".to_string()
                            } else {
                                format!("NOTIFICATIONS ({})", self.notifications.len())
                            };
                            ui.label(
                                RichText::new(hdr)
                                    .size(11.0)
                                    .strong()
                                    .color(self.theme.side_bar_title_fg),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(codicon::CLOSE)
                                                .font(FontId::new(
                                                    13.0,
                                                    FontFamily::Name(FONT_CODICON.into()),
                                                ))
                                                .color(self.theme.muted_fg),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Close")
                                    .clicked()
                                {
                                    close_req = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(codicon::CLEAR_ALL)
                                                .font(FontId::new(
                                                    13.0,
                                                    FontFamily::Name(FONT_CODICON.into()),
                                                ))
                                                .color(self.theme.muted_fg),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Clear All Notifications")
                                    .clicked()
                                {
                                    clear_all = true;
                                }
                                let dnd_glyph = if self.dnd_mode {
                                    codicon::BELL_SLASH
                                } else {
                                    codicon::BELL
                                };
                                let dnd_col = if self.dnd_mode {
                                    self.theme.accent
                                } else {
                                    self.theme.muted_fg
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(dnd_glyph)
                                                .font(FontId::new(
                                                    13.0,
                                                    FontFamily::Name(FONT_CODICON.into()),
                                                ))
                                                .color(dnd_col),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Toggle Do Not Disturb")
                                    .clicked()
                                {
                                    toggle_dnd = true;
                                }
                            });
                        });
                        ui.separator();
                        if self.notifications.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("No notifications yet.")
                                    .size(12.0)
                                    .color(self.theme.muted_fg),
                            );
                        } else {
                            let text_w = (w - 76.0).max(120.0);
                            ScrollArea::vertical()
                                .id_salt("notif_center_scroll")
                                .max_height(max_list_h)
                                .show(ui, |ui| {
                                    for item in self.notifications.iter().rev() {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(codicon::INFO)
                                                    .font(FontId::new(
                                                        13.5,
                                                        FontFamily::Name(FONT_CODICON.into()),
                                                    ))
                                                    .color(self.theme.info_fg),
                                            );
                                            ui.allocate_ui(vec2(text_w, 0.0), |ui| {
                                                ui.vertical(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&item.message)
                                                                .size(12.0)
                                                                .color(self.theme.side_bar_fg),
                                                        )
                                                        .wrap(),
                                                    );
                                                    ui.label(
                                                        RichText::new(&item.time_label)
                                                            .size(10.5)
                                                            .color(self.theme.muted_fg),
                                                    );
                                                });
                                            });
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(codicon::CLOSE)
                                                            .font(FontId::new(
                                                                11.5,
                                                                FontFamily::Name(
                                                                    FONT_CODICON.into(),
                                                                ),
                                                            ))
                                                            .color(self.theme.muted_fg),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                remove_id = Some(item.id);
                                            }
                                        });
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    });
            });

        if toggle_dnd {
            self.dnd_mode = !self.dnd_mode;
        }
        if clear_all {
            self.notifications.clear();
        } else if let Some(id) = remove_id {
            self.notifications.retain(|n| n.id != id);
        }
        if close_req {
            self.notifications_open = false;
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        self.toasts
            .retain(|t| t.created.elapsed() < Duration::from_secs(5));
        if self.toasts.is_empty() {
            return;
        }
        let screen = ctx.content_rect();
        let w = 368.0f32.min((screen.width() - 28.0).max(200.0));
        let msg_w = (w - 72.0).max(110.0);
        let mut y = (screen.max.y - 32.0).max(80.0);
        let mut dismiss_idx = None;
        for (idx, toast) in self.toasts.iter().enumerate().rev() {
            let age = toast.created.elapsed().as_secs_f32();
            let t = if self.settings.smooth_animations {
                ease_out_cubic(age / 0.20)
            } else {
                1.0
            };
            if t < 1.0 {
                ctx.request_repaint();
            }

            let slide_x = (1.0 - t) * 44.0;
            let anchor = Pos2::new((screen.max.x - 14.0 + slide_x).max(w + 14.0), y);
            let resp = egui::Area::new(Id::unique(("toast_notif", idx)))
                .order(egui::Order::Foreground)
                .pivot(Align2::RIGHT_BOTTOM)
                .fixed_pos(anchor)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(self.theme.glass_popup_bg)
                        .stroke(Stroke::new(1.0, self.theme.glass_rim))
                        .corner_radius(CornerRadius::same(11))
                        .shadow(egui::Shadow {
                            offset: [0, 6],
                            blur: 18,
                            spread: 0,
                            color: Color32::from_black_alpha(120),
                        })
                        .inner_margin(egui::Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(w - 24.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(codicon::INFO)
                                        .font(FontId::new(
                                            15.0,
                                            FontFamily::Name(FONT_CODICON.into()),
                                        ))
                                        .color(self.theme.info_fg),
                                );
                                ui.allocate_ui(vec2(msg_w, 0.0), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&toast.message)
                                                .size(12.5)
                                                .color(self.theme.side_bar_fg),
                                        )
                                        .wrap(),
                                    );
                                });
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(codicon::CLOSE)
                                                .font(FontId::new(
                                                    12.0,
                                                    FontFamily::Name(FONT_CODICON.into()),
                                                ))
                                                .color(self.theme.muted_fg),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    dismiss_idx = Some(idx);
                                }
                            });
                        });
                });
            y -= resp.response.rect.height() + 8.0;
        }
        if let Some(i) = dismiss_idx {
            self.toasts.remove(i);
        }
    }

    fn handle_window_resize_edges(&self, ctx: &egui::Context) {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_max {
            return;
        }
        let rect = ctx.content_rect();
        let edge = 5.0;
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let pressed = ctx.input(|i| i.pointer.primary_pressed());
        let Some(p) = pointer else { return };

        use egui::viewport::ResizeDirection;
        let left = (p.x - rect.min.x).abs() <= edge;
        let right = (rect.max.x - p.x).abs() <= edge;
        let top = (p.y - rect.min.y).abs() <= edge;
        let bottom = (rect.max.y - p.y).abs() <= edge;

        let dir = match (left, right, top, bottom) {
            (true, false, true, false) => {
                Some((ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe))
            }
            (false, true, true, false) => {
                Some((ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw))
            }
            (true, false, false, true) => {
                Some((ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw))
            }
            (false, true, false, true) => {
                Some((ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe))
            }
            (true, false, false, false) => {
                Some((ResizeDirection::West, egui::CursorIcon::ResizeHorizontal))
            }
            (false, true, false, false) => {
                Some((ResizeDirection::East, egui::CursorIcon::ResizeHorizontal))
            }
            (false, false, true, false) => {
                Some((ResizeDirection::North, egui::CursorIcon::ResizeVertical))
            }
            (false, false, false, true) => {
                Some((ResizeDirection::South, egui::CursorIcon::ResizeVertical))
            }
            _ => None,
        };

        if let Some((resize_dir, icon)) = dir {
            ctx.set_cursor_icon(icon);
            if pressed {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
            }
        }
    }
}

impl Drop for CowCodeApp {
    fn drop(&mut self) {
        self.terminal.sessions.clear();
    }
}

impl eframe::App for CowCodeApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.clear_rgba(self.settings.liquid_glass)
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let is_focused = ctx.input(|i| i.focused);

        if minimized {
            if !self.was_minimized {
                self.was_minimized = true;
                self.trim_all_caches(true);
            }
            return;
        }
        self.was_minimized = false;

        // Track interaction timestamps so idle/unfocused states drop memory and avoid timers
        let had_input = ctx.input(|i| !i.events.is_empty() || i.pointer.any_down());
        if had_input {
            self.last_interaction = Instant::now();
            self.trimmed_idle = false;
            self.trimmed_unfocused = false;
        } else if !is_focused
            && !self.trimmed_unfocused
            && self.last_interaction.elapsed() > Duration::from_secs(4)
        {
            self.trim_all_caches(false);
            self.trimmed_unfocused = true;
        } else if !self.trimmed_idle && self.last_interaction.elapsed() > Duration::from_secs(8) {
            self.trim_all_caches(false);
            self.trimmed_idle = true;
        }

        // Background SyntaxSet completion check
        if self.syntax.poll_ready() {
            for grp in &mut self.groups {
                for tab in &mut grp.tabs {
                    if let TabKind::Code { editor, .. } = &mut tab.kind {
                        editor.invalidate_visual_caches();
                    }
                }
            }
        }

        // Debounced live C/C++ syntax check while editing (arm repaint cleanly at 650ms)
        if self.settings.cpp_live_check
            && !self.cpp.checking
            && let Some((ref path, ver, since)) = self.pending_cpp_check
        {
            if since.elapsed() < Duration::from_millis(650) {
                let rem = Duration::from_millis(660).saturating_sub(since.elapsed());
                ctx.request_repaint_after(rem);
            } else {
                let target_path = path.clone();
                if self.last_cpp_checked_key.as_ref() != Some(&(target_path.clone(), ver)) {
                    let text =
                        self.groups[self.active_group]
                            .tabs
                            .iter()
                            .find_map(|t| match &t.kind {
                                TabKind::Code { buffer, .. }
                                    if buffer.path.as_deref() == Some(target_path.as_path()) =>
                                {
                                    Some(buffer.rope.to_string())
                                }
                                _ => None,
                            });
                    if let Some(txt) = text {
                        self.last_cpp_checked_key = Some((target_path.clone(), ver));
                        self.cpp.check_syntax_async(
                            target_path,
                            txt,
                            self.settings.cpp_standard,
                            ctx.clone(),
                        );
                    }
                }
                self.pending_cpp_check = None;
            }
        }

        // Poll C/C++ compiler & syntax worker results
        for cpp_res in self.cpp.poll() {
            match cpp_res {
                CppJobResult::SyntaxChecked {
                    source_path,
                    diagnostics,
                } => {
                    self.panel.set_cpp_diagnostics(&source_path, diagnostics);
                }
                CppJobResult::Built {
                    source_path,
                    output_exe,
                    run_after,
                    elapsed_ms,
                    logs,
                    diagnostics,
                    success,
                } => {
                    self.panel.set_cpp_diagnostics(&source_path, diagnostics);
                    for l in logs {
                        self.panel.log_output(l);
                    }
                    if !success {
                        self.panel.active_tab = BottomTab::Problems;
                        self.toggle_panel(Some(true));
                        self.notify("C/C++ build failed — check Problems & Output.");
                    } else if run_after && let Some(exe) = output_exe {
                        self.panel.active_tab = BottomTab::Terminal;
                        self.toggle_panel(Some(true));
                        let cwd = source_path.parent().or(self.workspace_root.as_deref());
                        let is_ps = self
                            .terminal
                            .sessions
                            .get(self.terminal.active_idx)
                            .map_or_else(ShellKind::default_for_os, |s| s.shell)
                            == ShellKind::PowerShell;
                        let inner = if is_ps {
                            format!("& {}", quote_shell_path(true, &exe))
                        } else {
                            quote_shell_path(false, &exe)
                        };
                        let run_cmd = wrap_shell_dir_cmd(is_ps, cwd, &inner);
                        self.terminal
                            .run_command_in_active(&run_cmd, cwd, ctx.clone());
                        self.notify(format!("Built & running ({elapsed_ms} ms)"));
                    }
                }
            }
        }

        // Only poll Git when focused every 15s (zero background CPU when unfocused!)
        let is_focused = ctx.input(|i| i.focused);
        if is_focused
            && self.workspace_root.is_some()
            && self.last_git_poll.elapsed() > Duration::from_secs(15)
        {
            self.last_git_poll = Instant::now();
            self.git
                .refresh(self.workspace_root.as_deref(), Some(ctx.clone()));
        }
        let _ = self.explorer.poll_index();
        if let Some(msg) = self
            .git
            .poll(self.workspace_root.as_deref(), Some(ctx.clone()))
        {
            self.notify(msg);
        }
        let _ = self.panel.poll();

        self.handle_window_resize_edges(&ctx);
        self.handle_global_shortcuts(&ctx);

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for p in dropped {
            if p.is_dir() {
                self.open_folder(p, &ctx);
            } else if p.is_file() {
                self.open_file(&p);
            }
        }

        self.show_title_bar(ui);
        self.show_status_bar(ui);
        self.show_activity_bar(ui);
        self.show_sidebar(ui);
        self.show_bottom_panel(ui);

        egui::CentralPanel::no_frame().show(ui, |ui| {
            self.show_editor_groups(ui);
        });

        match self.palette.show(
            &ctx,
            &self.theme,
            self.workspace_root.as_deref(),
            &self.explorer.all_files_index,
            self.settings.smooth_animations,
        ) {
            PaletteResult::OpenFile(p) => self.open_file(&p),
            PaletteResult::RunCommand(cmd) => self.run_command(&ctx, cmd),
            PaletteResult::GoToLine(line) => {
                if let Some(TabKind::Code { buffer, editor }) = self.groups[self.active_group]
                    .active_mut()
                    .map(|t| &mut t.kind)
                {
                    let pos = buffer.clamp_pos(Position::new(line, 0));
                    buffer.set_single_cursor(Selection::caret(pos));
                    let row_h = (editor.font_size * editor.line_height_mult).round();
                    editor.scroll_to_line(pos.line, row_h, 420.0);
                    editor.request_editor_focus = true;
                }
            }
            PaletteResult::Closed => {
                self.request_focus_active_editor();
            }
            PaletteResult::None => {}
        }

        let raw_title = self.window_title_text();
        let win_title = if raw_title.is_empty() {
            "CowCode".to_string()
        } else {
            raw_title
        };
        if win_title != self.last_window_title {
            self.last_window_title = win_title.clone();
            ctx.send_viewport_cmd(ViewportCommand::Title(win_title));
        }

        self.show_notification_center(&ctx);
        self.show_toasts(&ctx);
    }
}

enum WelcomeAction {
    NewFile,
    OpenFile,
    OpenFolder,
    OpenRecent(PathBuf),
    CommandPalette,
    Settings,
}

fn render_welcome_tab(
    ui: &mut Ui,
    theme: &VsTheme,
    recent_folders: &[PathBuf],
) -> Option<WelcomeAction> {
    let mut act = None;
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.editor_bg);

    ui.scope(|ui| {
        ui.set_clip_rect(rect);
        ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(50, 42))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (lrect, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                        paint_cowcode_logo(ui, lrect, theme.accent);
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("CowCode")
                                    .size(32.0)
                                    .strong()
                                    .color(theme.tab_active_fg),
                            );
                            ui.label(
                                RichText::new("Fast, Lightweight Rust Code Editor")
                                    .size(14.5)
                                    .color(theme.muted_fg),
                            );
                        });
                    });
                    ui.add_space(28.0);

                    ui.columns(2, |cols| {
                        cols[0].label(RichText::new("Start").size(16.0).color(theme.tab_active_fg));
                        cols[0].add_space(8.0);
                        if welcome_link(&mut cols[0], theme, codicon::NEW_FILE, "New File...") {
                            act = Some(WelcomeAction::NewFile);
                        }
                        if welcome_link(&mut cols[0], theme, codicon::GO_TO_FILE, "Open File...") {
                            act = Some(WelcomeAction::OpenFile);
                        }
                        if welcome_link(
                            &mut cols[0],
                            theme,
                            codicon::FOLDER_OPENED,
                            "Open Folder...",
                        ) {
                            act = Some(WelcomeAction::OpenFolder);
                        }

                        cols[0].add_space(24.0);
                        cols[0].label(
                            RichText::new("Recent")
                                .size(16.0)
                                .color(theme.tab_active_fg),
                        );
                        cols[0].add_space(8.0);
                        if recent_folders.is_empty() {
                            cols[0].label(
                                RichText::new("No recent folders")
                                    .size(12.5)
                                    .color(theme.muted_fg),
                            );
                        } else {
                            for p in recent_folders.iter().take(6) {
                                let name =
                                    p.file_name().and_then(|n| n.to_str()).unwrap_or("Folder");
                                let full = p.to_string_lossy();
                                let row_w = cols[0].available_width().max(120.0);
                                cols[0].allocate_ui(vec2(row_w, 22.0), |ui| {
                                    ui.set_clip_rect(ui.available_rect_before_wrap());
                                    ui.horizontal(|ui| {
                                        if welcome_text_link(
                                            ui,
                                            theme,
                                            None,
                                            name,
                                            13.0,
                                            Some(full.as_ref()),
                                        ) {
                                            act = Some(WelcomeAction::OpenRecent(p.clone()));
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(full.as_ref())
                                                    .size(12.0)
                                                    .color(theme.muted_fg),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(full.as_ref());
                                    });
                                });
                            }
                        }

                        cols[1].label(
                            RichText::new("Studio Actions")
                                .size(16.0)
                                .color(theme.tab_active_fg),
                        );
                        cols[1].add_space(10.0);

                        if welcome_card(
                            &mut cols[1],
                            theme,
                            codicon::NEW_FILE,
                            "Create a New File",
                            "Start coding immediately in any language and press F5 to run (Ctrl+N).",
                        ) {
                            act = Some(WelcomeAction::NewFile);
                        }
                        cols[1].add_space(10.0);
                        if welcome_card(
                            &mut cols[1],
                            theme,
                            codicon::ROCKET,
                            "Command Palette",
                            "Run any command, quick-open files, or switch themes (Ctrl+Shift+P)",
                        ) {
                            act = Some(WelcomeAction::CommandPalette);
                        }
                        cols[1].add_space(10.0);
                        if welcome_card(
                            &mut cols[1],
                            theme,
                            codicon::SETTINGS_GEAR,
                            "Theme & Font Settings",
                            "Customize color themes, JetBrains Mono NL, spacing & editor aids (Ctrl+,)",
                        ) {
                            act = Some(WelcomeAction::Settings);
                        }
                    });
                });
        });
    });
    act
}

fn welcome_text_link(
    ui: &mut Ui,
    theme: &VsTheme,
    glyph: Option<char>,
    label: &str,
    font_size: f32,
    tip: Option<&str>,
) -> bool {
    let text = match glyph {
        Some(g) => format!("{g}  {label}"),
        None => label.to_string(),
    };
    let g = ui.painter().layout_no_wrap(
        text.clone(),
        FontId::new(font_size, FontFamily::Proportional),
        theme.list_highlight_fg,
    );
    let (raw_r, resp) =
        ui.allocate_exact_size(vec2(g.size().x + 6.0, g.size().y + 4.0), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let col = theme
        .list_highlight_fg
        .lerp_to_gamma(Color32::WHITE, 0.25 * hover_t)
        .lerp_to_gamma(theme.pressed_accent_bg(), 0.35 * press_t);
    let g_paint =
        ui.painter()
            .layout_no_wrap(text, FontId::new(font_size, FontFamily::Proportional), col);
    let pos = Pos2::new(
        raw_r.min.x + 2.0,
        raw_r.center().y - g_paint.size().y * 0.5 + 0.8 * press_t,
    );
    ui.painter().galley(pos, g_paint, col);
    if let Some(tip_text) = tip {
        resp.on_hover_text(tip_text).clicked()
    } else {
        resp.clicked()
    }
}

fn welcome_link(ui: &mut Ui, theme: &VsTheme, glyph: char, label: &str) -> bool {
    welcome_text_link(ui, theme, Some(glyph), label, 13.5, None)
}

fn welcome_card(ui: &mut Ui, theme: &VsTheme, glyph: char, title: &str, desc: &str) -> bool {
    let card_w = ui.available_width().clamp(220.0, 480.0);
    let wrap_w = (card_w - 64.0).max(80.0);
    let title_g = ui.painter().layout(
        title.to_string(),
        FontId::new(13.5, FontFamily::Proportional),
        theme.tab_active_fg,
        wrap_w,
    );
    let desc_g = ui.painter().layout(
        desc.to_string(),
        FontId::new(11.5, FontFamily::Proportional),
        theme.muted_fg,
        wrap_w,
    );
    let card_h = (15.0 + title_g.size().y + 5.0 + desc_g.size().y + 15.0).max(68.0);
    let (raw_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let rect = tactile_rect(raw_rect, press_t);
    let bg = theme
        .side_bar_bg
        .lerp_to_gamma(theme.list_hover_bg, hover_t)
        .lerp_to_gamma(theme.pressed_secondary_bg(), press_t);
    paint_liquid_glass_panel(ui.painter(), rect, CornerRadius::same(11), bg, theme);
    if press_t > 0.05 || hover_t > 0.05 {
        let rim = if press_t > 0.05 {
            theme.focus_border.gamma_multiply(0.8 * press_t)
        } else {
            theme.focus_border.gamma_multiply(0.38 * hover_t)
        };
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(11),
            Stroke::new(1.0, rim),
            StrokeKind::Inside,
        );
    }
    let p = ui.painter().with_clip_rect(rect);
    p.text(
        Pos2::new(rect.min.x + 24.0, rect.center().y),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(20.0, FontFamily::Name(FONT_CODICON.into())),
        theme
            .accent
            .lerp_to_gamma(Color32::WHITE, 0.18 * hover_t)
            .lerp_to_gamma(theme.pressed_accent_bg(), 0.25 * press_t),
    );
    let title_pos = Pos2::new(rect.min.x + 48.0, rect.min.y + 15.0);
    let desc_pos = Pos2::new(rect.min.x + 48.0, title_pos.y + title_g.size().y + 5.0);
    p.galley(title_pos, title_g, theme.tab_active_fg);
    p.galley(desc_pos, desc_g, theme.muted_fg);
    resp.clicked()
}

fn menu_item(ui: &mut Ui, label: &str, shortcut: &str) -> bool {
    let w = ui.available_width().max(246.0);
    let btn = if shortcut.is_empty() {
        egui::Button::new(label)
    } else {
        egui::Button::new(label).right_text(RichText::new(shortcut).size(11.5).weak())
    };
    ui.add(btn.min_size(vec2(w, 23.0))).clicked()
}

fn title_toggle_btn(ui: &mut Ui, theme: &VsTheme, glyph: char, active: bool, tip: &str) -> bool {
    let (raw_r, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let r = paint_tactile_icon_bg(
        ui,
        theme,
        raw_r,
        6,
        active,
        theme.list_hover_bg,
        hover_t,
        press_t,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(15.0, FontFamily::Name(FONT_CODICON.into())),
        if active || hover_t > 0.2 {
            theme.title_bar_fg
        } else {
            theme.muted_fg
        },
    );
    resp.on_hover_text(tip).clicked()
}

fn status_item_btn(ui: &mut Ui, theme: &VsTheme, text: &str, tip: &str) -> bool {
    let g = ui.painter().layout_no_wrap(
        text.to_string(),
        FontId::new(11.5, FontFamily::Proportional),
        theme.status_bar_fg,
    );
    let w = (g.size().x + 14.0).max(24.0);
    let (raw_r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let r = paint_tactile_icon_bg(
        ui,
        theme,
        raw_r,
        5,
        false,
        theme.status_bar_hover_bg,
        hover_t,
        press_t,
    );
    ui.painter().galley(
        Pos2::new(
            r.center().x - g.size().x * 0.5,
            r.center().y - g.size().y * 0.5,
        ),
        g,
        theme.status_bar_fg,
    );
    resp.on_hover_text(tip).clicked()
}

fn paint_cowcode_logo(ui: &Ui, rect: Rect, color: Color32) {
    let p = ui.painter();
    let x0 = rect.min.x;
    let y0 = rect.min.y;
    let w = rect.width();
    let h = rect.height();

    p.rect_filled(
        rect,
        CornerRadius::same((w * 0.28).round() as u8),
        color.gamma_multiply(0.22),
    );
    p.rect_stroke(
        rect,
        CornerRadius::same((w * 0.28).round() as u8),
        Stroke::new((w * 0.08).max(1.2), color),
        StrokeKind::Inside,
    );
    // Clean stylized horn curves + C arc
    let sw = (w * 0.11).max(1.6);
    p.line_segment(
        [
            Pos2::new(x0 + w * 0.24, y0 + h * 0.22),
            Pos2::new(x0 + w * 0.36, y0 + h * 0.38),
        ],
        Stroke::new(sw, color),
    );
    p.line_segment(
        [
            Pos2::new(x0 + w * 0.76, y0 + h * 0.22),
            Pos2::new(x0 + w * 0.64, y0 + h * 0.38),
        ],
        Stroke::new(sw, color),
    );
    p.line_segment(
        [
            Pos2::new(x0 + w * 0.36, y0 + h * 0.38),
            Pos2::new(x0 + w * 0.36, y0 + h * 0.72),
        ],
        Stroke::new(sw, color),
    );
    p.line_segment(
        [
            Pos2::new(x0 + w * 0.36, y0 + h * 0.72),
            Pos2::new(x0 + w * 0.68, y0 + h * 0.72),
        ],
        Stroke::new(sw, color),
    );
}

fn configure_fonts(ctx: &egui::Context, code_font: CodeFontChoice) {
    let mut fonts = FontDefinitions::empty();

    fonts.font_data.insert(
        FONT_UI_INTER.to_owned(),
        Arc::new(FontData::from_static(INTER_FONT_BYTES)),
    );
    fonts.font_data.insert(
        FONT_MONO_JETBRAINS.to_owned(),
        Arc::new(FontData::from_static(JETBRAINS_MONO_BYTES)),
    );

    let mut mono_list = Vec::new();
    if code_font == CodeFontChoice::Consolas
        && let Ok(consola) = fs::read(r"C:\Windows\Fonts\consola.ttf")
    {
        fonts.font_data.insert(
            FONT_MONO_CONSOLAS.to_owned(),
            Arc::new(FontData::from_owned(consola)),
        );
        mono_list.push(FONT_MONO_CONSOLAS.to_owned());
    }
    mono_list.push(FONT_MONO_JETBRAINS.to_owned());
    mono_list.push(FONT_UI_INTER.to_owned());

    fonts.font_data.insert(
        FONT_CODICON.to_owned(),
        Arc::new(FontData::from_static(CODICON_FONT_BYTES)),
    );
    fonts.font_data.insert(
        FONT_SETI.to_owned(),
        Arc::new(FontData::from_static(SETI_FONT_BYTES)),
    );

    fonts.families.insert(
        FontFamily::Proportional,
        vec![
            FONT_UI_INTER.to_owned(),
            FONT_MONO_JETBRAINS.to_owned(),
            FONT_CODICON.to_owned(),
        ],
    );
    fonts.families.insert(FontFamily::Monospace, mono_list);
    fonts.families.insert(
        FontFamily::Name(FONT_CODICON.into()),
        vec![FONT_CODICON.to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name(FONT_SETI.into()),
        vec![FONT_SETI.to_owned()],
    );

    ctx.set_fonts(fonts);
}

fn scan_local_vscode_extensions() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return out;
    };
    let ext_dir = home.join(".vscode").join("extensions");
    let Ok(rd) = fs::read_dir(ext_dir) else {
        return out;
    };
    for ent in rd.flatten() {
        if ent.path().is_dir() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if let Some((id, ver)) = name.rsplit_once('-') {
                out.push((id.to_string(), ver.to_string()));
            } else {
                out.push((name, String::new()));
            }
        }
    }
    out.sort();
    out
}

fn has_exe_on_path(bin: &str) -> bool {
    let Some(path_os) = std::env::var_os("PATH") else {
        return false;
    };
    #[cfg(windows)]
    const EXTS: &[&str] = &["", ".exe", ".cmd", ".bat"];
    #[cfg(not(windows))]
    const EXTS: &[&str] = &[""];
    std::env::split_paths(&path_os).any(|dir| {
        EXTS.iter()
            .any(|ext| dir.join(format!("{bin}{ext}")).is_file())
    })
}

fn pick_python_runner() -> &'static str {
    #[cfg(windows)]
    {
        if has_exe_on_path("python") {
            "python"
        } else if has_exe_on_path("py") {
            "py"
        } else {
            "python"
        }
    }
    #[cfg(not(windows))]
    {
        if has_exe_on_path("python3") {
            "python3"
        } else if has_exe_on_path("python") {
            "python"
        } else {
            "python3"
        }
    }
}

fn quote_shell_path(is_ps: bool, path: &Path) -> String {
    if is_ps {
        format!("'{}'", path.to_string_lossy().replace('\'', "''"))
    } else if cfg!(windows) {
        format!("\"{}\"", path.display())
    } else {
        format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
    }
}

fn wrap_shell_dir_cmd(is_ps: bool, cwd: Option<&Path>, inner: &str) -> String {
    match (is_ps, cwd) {
        (true, Some(dir)) => {
            let dir_esc = dir.to_string_lossy().replace('\'', "''");
            format!("Set-Location -LiteralPath '{dir_esc}'; {inner}")
        }
        (false, Some(dir)) if cfg!(windows) => format!("cd /d \"{}\" && {inner}", dir.display()),
        (false, Some(dir)) => {
            let dir_esc = dir.to_string_lossy().replace('\'', "'\\''");
            format!("cd -- '{dir_esc}' && {inner}")
        }
        (_, None) => inner.to_string(),
    }
}

fn infer_unsaved_script_ext(lower_title: &str, text: &str) -> Option<&'static str> {
    if let Some(ext) = [
        ".py", ".js", ".mjs", ".ts", ".ps1", ".bat", ".cmd", ".sh", ".go", ".rb", ".lua", ".rs",
    ]
    .into_iter()
    .find(|ext| lower_title.ends_with(ext))
    {
        return Some(ext);
    }
    if let Some(first_line) = text.lines().next()
        && first_line.starts_with("#!")
    {
        let shebang = first_line.to_ascii_lowercase();
        if shebang.contains("python") {
            return Some(".py");
        }
        if shebang.contains("node") || shebang.contains("deno") || shebang.contains("bun") {
            return Some(".js");
        }
        if shebang.contains("pwsh") || shebang.contains("powershell") {
            return Some(".ps1");
        }
        if shebang.contains("bash") || shebang.ends_with("/sh") {
            return Some(".sh");
        }
    }
    if text.contains("fn main(") {
        return Some(".rs");
    }
    None
}

fn find_cargo_root(file: &Path) -> Option<PathBuf> {
    let start = if file.file_name().is_some_and(|n| n == "Cargo.toml") {
        0
    } else {
        1
    };
    file.ancestors()
        .skip(start)
        .find(|dir| dir.join("Cargo.toml").is_file())
        .map(Path::to_path_buf)
}

fn resolve_non_cpp_run_target(
    active_file: Option<&Path>,
    workspace_root: Option<&Path>,
    custom_cmd: &str,
    is_ps: bool,
    python_cmd: &str,
) -> (Option<PathBuf>, String) {
    if let Some(p) = active_file {
        let file_dir = p.parent().map(Path::to_path_buf);
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let qp = quote_shell_path(is_ps, p);
        match ext.as_str() {
            "py" | "pyw" => {
                let cmd =
                    wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("{python_cmd} {qp}"));
                return (file_dir, cmd);
            }
            "js" | "mjs" | "cjs" => {
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("node {qp}"));
                return (file_dir, cmd);
            }
            "ts" => {
                let runner = if has_exe_on_path("tsx") {
                    "tsx"
                } else if has_exe_on_path("bun") {
                    "bun run"
                } else {
                    "node"
                };
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("{runner} {qp}"));
                return (file_dir, cmd);
            }
            "ps1" => {
                let cmd = wrap_shell_dir_cmd(
                    is_ps,
                    file_dir.as_deref(),
                    &format!("powershell -ExecutionPolicy Bypass -File {qp}"),
                );
                return (file_dir, cmd);
            }
            "bat" | "cmd" => {
                let inner = if is_ps { format!("& {qp}") } else { qp };
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &inner);
                return (file_dir, cmd);
            }
            "sh" => {
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("bash {qp}"));
                return (file_dir, cmd);
            }
            "go" => {
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("go run {qp}"));
                return (file_dir, cmd);
            }
            "rb" => {
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("ruby {qp}"));
                return (file_dir, cmd);
            }
            "lua" => {
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &format!("lua {qp}"));
                return (file_dir, cmd);
            }
            "rs" => {
                if let Some(cargo_root) = find_cargo_root(p) {
                    let cmd = wrap_shell_dir_cmd(is_ps, Some(&cargo_root), "cargo run");
                    return (Some(cargo_root), cmd);
                }
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("main");
                let suffix = if cfg!(windows) { ".exe" } else { "" };
                let exe = std::env::temp_dir()
                    .join("cowcode_rust_bin")
                    .join(format!("{stem}{suffix}"));
                if let Some(parent) = exe.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let qexe = quote_shell_path(is_ps, &exe);
                let inner = if is_ps {
                    format!("rustc {qp} -o {qexe}; if ($LASTEXITCODE -eq 0) {{ & {qexe} }}")
                } else {
                    format!("rustc {qp} -o {qexe} && {qexe}")
                };
                let cmd = wrap_shell_dir_cmd(is_ps, file_dir.as_deref(), &inner);
                return (file_dir, cmd);
            }
            _ => {}
        }
        if p.file_name().is_some_and(|n| n == "Cargo.toml")
            && let Some(cargo_root) = find_cargo_root(p)
        {
            return (
                Some(cargo_root.clone()),
                wrap_shell_dir_cmd(is_ps, Some(&cargo_root), "cargo run"),
            );
        }
    } else if let Some(root) = workspace_root
        && root.join("Cargo.toml").is_file()
    {
        return (
            Some(root.to_path_buf()),
            wrap_shell_dir_cmd(is_ps, Some(root), "cargo run"),
        );
    }

    let fallback_cwd = active_file
        .and_then(|p| p.parent())
        .or(workspace_root)
        .map(Path::to_path_buf);
    (fallback_cwd, custom_cmd.to_string())
}

fn format_window_title(active_tab_title: Option<&str>, _workspace_name: Option<&str>) -> String {
    active_tab_title.unwrap_or_default().to_string()
}

fn clean_path_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

fn breadcrumb_segments(path: &Path, workspace_root: Option<&Path>) -> Vec<String> {
    let rel = workspace_root
        .and_then(|r| path.strip_prefix(r).ok())
        .unwrap_or(path);
    let mut parts: Vec<String> = Vec::new();
    for comp in rel.components() {
        match comp {
            std::path::Component::Prefix(p) => {
                let cleaned = clean_path_prefix(&p.as_os_str().to_string_lossy());
                if !cleaned.is_empty() {
                    parts.push(cleaned);
                }
            }
            std::path::Component::RootDir => {
                // Skip standalone `\` right after `C:` on Windows so paths read `C: > Users > ...` cleanly
                if parts.is_empty() && !cfg!(windows) {
                    parts.push("/".to_string());
                }
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => parts.push("..".to_string()),
            std::path::Component::Normal(s) => {
                let text = s.to_string_lossy().into_owned();
                if !text.is_empty() {
                    parts.push(text);
                }
            }
        }
    }
    if parts.is_empty() {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            parts.push(name.to_string());
        } else {
            parts.push(clean_path_prefix(&path.to_string_lossy()));
        }
    }
    parts
}

fn render_breadcrumbs(
    ui: &mut Ui,
    group_idx: usize,
    bc_rect: Rect,
    path: &Path,
    parts: &[String],
    theme: &VsTheme,
) {
    ui.painter()
        .rect_filled(bc_rect, CornerRadius::ZERO, theme.editor_bg);
    if parts.is_empty() {
        return;
    }

    let bc_resp = ui.interact(bc_rect, Id::unique(("bc_bar", group_idx)), Sense::hover());
    bc_resp.on_hover_ui(|ui| {
        ui.label(RichText::new(path.display().to_string()).size(11.5));
    });

    let bc_clip = Rect::from_min_max(
        Pos2::new(bc_rect.min.x + 12.0, bc_rect.min.y),
        Pos2::new(
            (bc_rect.max.x - 10.0).max(bc_rect.min.x + 24.0),
            bc_rect.max.y,
        ),
    );
    let avail_w = bc_clip.width();
    let painter = ui.painter().with_clip_rect(bc_clip);
    let text_font = FontId::new(12.0, FontFamily::Proportional);
    let chev_font = FontId::new(11.0, FontFamily::Name(FONT_CODICON.into()));
    let chev_col = theme.muted_fg.gamma_multiply(0.8);
    let chev_step = 14.0f32;
    let cy = bc_rect.center().y;

    let (folders, file_part) = parts.split_at(parts.len() - 1);
    let file_name = &file_part[0];
    let ic = file_icon(path, theme.is_light);
    let file_col = theme.side_bar_fg;
    let name_galley = painter.layout_no_wrap(file_name.clone(), text_font.clone(), file_col);
    let file_block_w = 17.0 + name_galley.size().x;

    let folder_galleys: Vec<Arc<egui::Galley>> = folders
        .iter()
        .map(|seg| painter.layout_no_wrap(seg.clone(), text_font.clone(), theme.muted_fg))
        .collect();
    let mut skip = 0usize;
    let ellipsis_galley = if folder_galleys.is_empty() {
        None
    } else {
        Some(painter.layout_no_wrap("...".to_string(), text_font.clone(), theme.muted_fg))
    };

    loop {
        let mut total_w = file_block_w;
        if skip > 0
            && let Some(ref eg) = ellipsis_galley
        {
            total_w += eg.size().x + chev_step;
        }
        for fg in folder_galleys.iter().skip(skip) {
            total_w += fg.size().x + chev_step;
        }
        if total_w <= avail_w || skip >= folder_galleys.len() {
            break;
        }
        skip += 1;
    }

    let mut x = bc_clip.min.x + 2.0;
    let chev_str = codicon::CHEVRON_RIGHT.to_string();

    if skip > 0
        && let Some(eg) = ellipsis_galley
    {
        let ew = eg.size().x;
        let ey = cy - eg.size().y * 0.5;
        painter.galley(Pos2::new(x, ey), eg, theme.muted_fg);
        x += ew;
        painter.text(
            Pos2::new(x + chev_step * 0.5, cy),
            Align2::CENTER_CENTER,
            &chev_str,
            chev_font.clone(),
            chev_col,
        );
        x += chev_step;
    }

    for fg in folder_galleys.into_iter().skip(skip) {
        let fw = fg.size().x;
        let fy = cy - fg.size().y * 0.5;
        painter.galley(Pos2::new(x, fy), fg, theme.muted_fg);
        x += fw;
        painter.text(
            Pos2::new(x + chev_step * 0.5, cy),
            Align2::CENTER_CENTER,
            &chev_str,
            chev_font.clone(),
            chev_col,
        );
        x += chev_step;
    }

    // Place the file icon right before the filename, matching VS Code (`C: > ... > [C++] cow.cpp`)
    painter.text(
        Pos2::new(x + 6.5, cy),
        Align2::CENTER_CENTER,
        ic.glyph.to_string(),
        FontId::new(13.5, FontFamily::Name(ic.font.into())),
        ic.color,
    );
    x += 17.0;
    let ny = cy - name_galley.size().y * 0.5;
    painter.galley(Pos2::new(x, ny), name_galley, file_col);
}

fn lowest_unused_untitled_index<'a>(
    open_untitled_titles: impl IntoIterator<Item = &'a str>,
) -> usize {
    let used: std::collections::HashSet<&'a str> = open_untitled_titles.into_iter().collect();
    let mut n = 1usize;
    while used.contains(format!("Untitled-{n}").as_str()) {
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::{
        breadcrumb_segments, format_window_title, infer_unsaved_script_ext,
        lowest_unused_untitled_index, resolve_non_cpp_run_target,
    };
    use crate::workbench::palette::COMMANDS;
    use std::path::Path;

    #[test]
    fn reuses_lowest_closed_untitled_number() {
        assert_eq!(lowest_unused_untitled_index([]), 1);
        assert_eq!(lowest_unused_untitled_index(["Untitled-1"]), 2);
        assert_eq!(lowest_unused_untitled_index(["Untitled-2"]), 1);
        assert_eq!(
            lowest_unused_untitled_index(["Untitled-1", "Untitled-2", "Untitled-4"]),
            3
        );
    }

    #[test]
    fn window_title_matches_open_file_and_workspace_states() {
        assert_eq!(format_window_title(None, None), "");
        assert_eq!(format_window_title(None, Some("rustVScode")), "");
        assert_eq!(format_window_title(Some("cow.cpp"), None), "cow.cpp");
        assert_eq!(
            format_window_title(Some("cow.cpp"), Some("myproj")),
            "cow.cpp"
        );
    }

    #[cfg(windows)]
    #[test]
    fn breadcrumb_segments_skip_windows_root_backslash_and_strip_prefix() {
        assert_eq!(
            breadcrumb_segments(
                Path::new(r"C:\Users\mayan\OneDrive\Documents\cow.cpp"),
                None
            ),
            vec!["C:", "Users", "mayan", "OneDrive", "Documents", "cow.cpp"]
        );
        assert_eq!(
            breadcrumb_segments(
                Path::new(r"\\?\C:\Users\mayan\OneDrive\Documents\cow.cpp"),
                None
            ),
            vec!["C:", "Users", "mayan", "OneDrive", "Documents", "cow.cpp"]
        );
        assert_eq!(
            breadcrumb_segments(
                Path::new(r"C:\Users\mayan\proj\src\main.rs"),
                Some(Path::new(r"C:\Users\mayan\proj"))
            ),
            vec!["src", "main.rs"]
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn breadcrumb_segments_handle_unix_paths_and_strip_prefix() {
        assert_eq!(
            breadcrumb_segments(Path::new("/home/user/proj/cow.cpp"), None),
            vec!["/", "home", "user", "proj", "cow.cpp"]
        );
        assert_eq!(
            breadcrumb_segments(
                Path::new("/home/user/proj/src/main.rs"),
                Some(Path::new("/home/user/proj"))
            ),
            vec!["src", "main.rs"]
        );
    }

    #[test]
    fn active_python_or_script_is_not_hijacked_by_workspace_cargo_toml() {
        let cargo_ws = Path::new(env!("CARGO_MANIFEST_DIR"));
        let docs_dir = if cfg!(windows) {
            Path::new(r"C:\Users\mayan\Documents")
        } else {
            Path::new("/tmp/cowcode_docs")
        };
        let py_file = docs_dir.join("hello.py");
        let is_ps = cfg!(windows);
        let py_bin = if cfg!(windows) { "python" } else { "python3" };
        let (cwd, cmd) =
            resolve_non_cpp_run_target(Some(&py_file), Some(cargo_ws), "cargo run", is_ps, py_bin);
        assert_eq!(cwd.as_deref(), Some(docs_dir));
        assert!(
            cmd.contains(&format!("{py_bin} '{}'", py_file.display())),
            "unexpected command: {cmd}"
        );
        assert!(
            !cmd.contains("cargo run"),
            "workspace Cargo.toml must never hijack an active .py file: {cmd}"
        );

        let js_file = cargo_ws.join("demo.js");
        let (_, js_cmd) =
            resolve_non_cpp_run_target(Some(&js_file), Some(cargo_ws), "cargo run", is_ps, py_bin);
        let expected_js = format!("node '{}'", js_file.display());
        assert!(js_cmd.contains(&expected_js), "unexpected js cmd: {js_cmd}");
        assert!(!js_cmd.contains("cargo run"));

        // Standalone .rs outside a Cargo crate uses rustc instead of an unrelated workspace Cargo.toml
        let solo_rs = docs_dir.join("solo.rs");
        let (_, rs_cmd) =
            resolve_non_cpp_run_target(Some(&solo_rs), Some(cargo_ws), "cargo run", is_ps, py_bin);
        assert!(
            rs_cmd.contains(&format!("rustc '{}'", solo_rs.display())),
            "unexpected rs cmd: {rs_cmd}"
        );
        assert!(!rs_cmd.contains("cargo run"));

        // .rs inside the Cargo crate itself still uses cargo run
        let crate_rs = cargo_ws.join("src").join("main.rs");
        let (crate_cwd, crate_cmd) = resolve_non_cpp_run_target(
            Some(&crate_rs),
            Some(cargo_ws),
            "cargo run",
            is_ps,
            py_bin,
        );
        assert_eq!(crate_cwd.as_deref(), Some(cargo_ws));
        assert!(crate_cmd.contains("cargo run"));

        // Unsaved shebang & extension detection
        assert_eq!(
            infer_unsaved_script_ext("untitled-1", "#!/usr/bin/env python3\nprint(1)"),
            Some(".py")
        );
        assert_eq!(
            infer_unsaved_script_ext("scratch.py", "print(1)"),
            Some(".py")
        );
        assert_eq!(
            infer_unsaved_script_ext("untitled-1", "fn main() { println!(\"hi\"); }"),
            Some(".rs")
        );
        assert_eq!(infer_unsaved_script_ext("untitled-1", "x = 1"), None);
    }

    #[test]
    fn command_palette_entries_have_known_handlers() {
        const HANDLED: &[&str] = &[
            "run.cpp_or_project",
            "file.open_folder",
            "file.open_file",
            "file.new_file",
            "file.save",
            "file.save_as",
            "file.save_all",
            "file.close_tab",
            "view.split_right",
            "view.toggle_sidebar",
            "view.toggle_panel",
            "view.toggle_terminal",
            "terminal.new",
            "view.explorer",
            "view.search",
            "view.git",
            "view.run",
            "view.extensions",
            "view.minimap",
            "view.whitespace",
            "view.zoom_in",
            "view.zoom_out",
            "edit.find",
            "edit.replace",
            "edit.comment",
            "go.line",
            "go.file",
            "run.cargo_check",
            "run.cargo_test",
            "git.refresh",
            "theme.liquid_glass_dark",
            "theme.liquid_glass_light",
            "theme.dark_modern",
            "theme.dark_2026",
            "theme.dark_plus",
            "theme.light_modern",
            "prefs.settings",
            "help.welcome",
        ];
        for c in COMMANDS {
            assert!(
                HANDLED.contains(&c.id),
                "command `{}` missing from HANDLED check",
                c.id
            );
        }
    }
}
