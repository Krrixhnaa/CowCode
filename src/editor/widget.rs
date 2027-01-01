use crate::anim::{Spring, ease_out_cubic};
use crate::editor::buffer::{LineDiffKind, Motion, Position, Selection, TextBuffer, is_word_char};
use crate::icons::{FONT_CODICON, codicon};
use crate::syntax::{HighlightCache, SyntaxEngine};
use crate::theme::{VsTheme, VsThemeKind, paint_liquid_glass_panel};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Event, EventFilter, FontFamily, FontId, Galley, Id,
    Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextFormat, Ui, Vec2,
    text::{CCursor, LayoutJob},
    vec2,
};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

const MAX_GALLEY_CACHE: usize = 96;
const MINIMAP_CAP_LINES: usize = 25_000;
const MAX_LINE_SHAPED_BYTES: usize = 8192;

static SHARED_CLIPBOARD: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();

pub fn read_clipboard_text() -> Option<String> {
    let lock = SHARED_CLIPBOARD.get_or_init(|| Mutex::new(arboard::Clipboard::new().ok()));
    let mut guard = lock.lock().ok()?;
    if guard.is_none() {
        *guard = arboard::Clipboard::new().ok();
    }
    guard.as_mut()?.get_text().ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug)]
pub struct DiagnosticItem {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub severity: DiagnosticSeverity,
}

#[derive(Clone, Debug)]
pub struct FindState {
    pub open: bool,
    pub replace_open: bool,
    pub query: String,
    pub replacement: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub focus_input: bool,
    pub current_match_idx: usize,
    pub opened_at: Instant,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            open: false,
            replace_open: false,
            query: String::new(),
            replacement: String::new(),
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            focus_input: false,
            current_match_idx: 0,
            opened_at: Instant::now(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SuggestState {
    pub open: bool,
    pub items: Vec<(String, SuggestKind)>,
    pub selected: usize,
    pub word_start: Position,
    pub dismissed_at_version: u64,
    pub opened_at: Instant,
    pub user_navigated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestKind {
    Keyword,
    Function,
    Type,
    Word,
}

impl Default for SuggestState {
    fn default() -> Self {
        Self {
            open: false,
            items: Vec::new(),
            selected: 0,
            word_start: Position::new(0, 0),
            dismissed_at_version: 0,
            opened_at: Instant::now(),
            user_navigated: false,
        }
    }
}

type PrimCaretKey = (u64, Position, u32, VsThemeKind, usize, bool, bool);

pub struct EditorState {
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub scroll_x_spring: Spring,
    pub scroll_y_spring: Spring,
    pub target_scroll_y: Option<f32>,
    caret_x_spring: Spring,
    caret_y_spring: Spring,
    caret_spring_init: bool,
    pub highlight_cache: HighlightCache,
    galley_cache: HashMap<usize, Arc<Galley>>,
    galley_lru: VecDeque<usize>,
    galley_key: (u64, u32, VsThemeKind, usize, bool, bool),
    line_num_cache: HashMap<(usize, bool), Arc<Galley>>,
    line_num_key: (u32, Color32, Color32),
    cached_prim_caret_x: Option<(PrimCaretKey, f32)>,
    cached_find_key: Option<(u64, String, bool, bool, bool)>,
    cached_find_matches: Arc<[(Position, Position)]>,
    cached_bracket_key: Option<(u64, Position)>,
    cached_bracket: Option<(Position, Position)>,
    cached_word_hl_key: Option<(u64, Selection, usize, usize)>,
    cached_word_hl: Arc<[(usize, usize, usize)]>,
    cached_char_w: Option<(u32, f32)>,
    heavy_sync_due: Option<Instant>,
    cached_minimap_version: u64,
    cached_minimap_metrics: Vec<(u16, u16)>,
    pub find: FindState,
    pub suggest: SuggestState,
    pub last_cursor_activity: Instant,
    pub dragging_selection: bool,
    pub cached_diff_version: u64,
    pub cached_diff_marks: Vec<LineDiffKind>,
    pub show_line_numbers: bool,
    pub show_minimap: bool,
    pub show_indent_guides: bool,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub auto_close_pairs: bool,
    pub font_size: f32,
    pub render_whitespace: bool,
    pub smooth_animations: bool,
    pub line_height_mult: f32,
    pub request_editor_focus: bool,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            scroll_x: 0.0,
            scroll_y: 0.0,
            scroll_x_spring: Spring::scroll(0.0),
            scroll_y_spring: Spring::scroll(0.0),
            target_scroll_y: None,
            caret_x_spring: Spring::snappy(0.0),
            caret_y_spring: Spring::snappy(0.0),
            caret_spring_init: false,
            highlight_cache: HighlightCache::new(),
            galley_cache: HashMap::new(),
            galley_lru: VecDeque::new(),
            galley_key: (0, 0, VsThemeKind::LiquidGlassDark, 4, false, false),
            line_num_cache: HashMap::new(),
            line_num_key: (0, Color32::TRANSPARENT, Color32::TRANSPARENT),
            cached_prim_caret_x: None,
            cached_find_key: None,
            cached_find_matches: Arc::from([]),
            cached_bracket_key: None,
            cached_bracket: None,
            cached_word_hl_key: None,
            cached_word_hl: Arc::from([]),
            cached_char_w: None,
            heavy_sync_due: None,
            cached_minimap_version: 0,
            cached_minimap_metrics: Vec::new(),
            find: FindState::default(),
            suggest: SuggestState::default(),
            last_cursor_activity: Instant::now(),
            dragging_selection: false,
            cached_diff_version: 0,
            cached_diff_marks: Vec::new(),
            show_line_numbers: true,
            show_minimap: true,
            show_indent_guides: false,
            tab_size: 4,
            insert_spaces: true,
            auto_close_pairs: true,
            font_size: 14.0,
            render_whitespace: false,
            smooth_animations: true,
            line_height_mult: 1.54,
            request_editor_focus: false,
        }
    }
}

impl EditorState {
    pub fn invalidate_visual_caches(&mut self) {
        self.galley_cache.clear();
        self.galley_lru.clear();
        self.line_num_cache.clear();
        self.cached_prim_caret_x = None;
        self.cached_word_hl_key = None;
        self.cached_word_hl = Arc::from([]);
        self.cached_char_w = None;
        self.highlight_cache.invalidate();
    }

    pub fn trim_memory(&mut self) {
        // Drop all cached glyph meshes when tab goes idle or backgrounded; visible viewport re-shapes lazily.
        self.galley_cache.clear();
        self.galley_lru.clear();
        self.galley_cache.shrink_to_fit();
        self.galley_lru.shrink_to_fit();
        self.line_num_cache.clear();
        self.line_num_cache.shrink_to_fit();
        self.cached_prim_caret_x = None;
        self.cached_find_key = None;
        self.cached_find_matches = Arc::from([]);
        self.cached_word_hl_key = None;
        self.cached_word_hl = Arc::from([]);
        self.cached_char_w = None;
        self.highlight_cache.trim_memory();
        self.cached_minimap_metrics.shrink_to_fit();
        self.cached_diff_marks.shrink_to_fit();
    }

    pub fn scroll_to_line(&mut self, line: usize, row_h: f32, viewport_h: f32) {
        let target_y = (line as f32 * row_h - viewport_h * 0.35).max(0.0);
        self.target_scroll_y = Some(target_y);
    }

    pub fn ensure_cursor_visible_x(
        &mut self,
        line: usize,
        local_x: f32,
        char_w: f32,
        row_h: f32,
        code_rect: Rect,
        max_scroll_y: f32,
    ) {
        let y = line as f32 * row_h;
        let mut target_y = self.scroll_y_spring.target.clamp(0.0, max_scroll_y);
        if y < target_y {
            target_y = y;
        } else if y + row_h > target_y + code_rect.height() {
            target_y = (y + row_h - code_rect.height()).max(0.0);
        }
        target_y = target_y.clamp(0.0, max_scroll_y);
        self.scroll_y_spring.set_target(target_y);
        if !self.smooth_animations {
            self.scroll_y_spring.snap_to(target_y);
            self.scroll_y = target_y;
        }

        let pad = char_w * 4.0;
        let mut target_x = self.scroll_x_spring.target;
        if local_x < target_x {
            target_x = (local_x - pad).max(0.0);
        } else if local_x + pad > target_x + code_rect.width() {
            target_x = (local_x + pad - code_rect.width()).max(0.0);
        }
        self.scroll_x_spring.set_target(target_x);
        if !self.smooth_animations {
            self.scroll_x_spring.snap_to(target_x);
            self.scroll_x = target_x;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorAction {
    None,
    Modified,
    OpenCommandPalette,
    FontSizeChanged(i32),
}

pub struct EditorWidget<'a> {
    pub id: Id,
    pub buffer: &'a mut TextBuffer,
    pub state: &'a mut EditorState,
    pub theme: &'a VsTheme,
    pub syntax: &'a SyntaxEngine,
    pub diagnostics: &'a [DiagnosticItem],
    pub is_focused_group: bool,
    pub workspace_words: &'a [String],
    pub modal_open: bool,
}

impl<'a> EditorWidget<'a> {
    pub fn show(mut self, ui: &mut Ui) -> EditorAction {
        let mut action = EditorAction::None;
        let rect = ui.available_rect_before_wrap();
        if rect.width() < 20.0 || rect.height() < 20.0 {
            return action;
        }

        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, self.theme.editor_bg);

        let dt = ui.input(|i| i.stable_dt);

        let mono_font = FontId::new(self.state.font_size, FontFamily::Monospace);
        let size_bits = self.state.font_size.to_bits();
        let char_w = if let Some((k, w)) = self.state.cached_char_w
            && k == size_bits
        {
            w
        } else {
            let w = (ui
                .painter()
                .layout_no_wrap(
                    "MMMMMMMMMM".to_string(),
                    mono_font.clone(),
                    self.theme.editor_fg,
                )
                .size()
                .x
                / 10.0)
                .max(6.0);
            self.state.cached_char_w = Some((size_bits, w));
            w
        };
        let row_h = (self.state.font_size * self.state.line_height_mult)
            .round()
            .max(16.0);

        let line_count = self.buffer.line_count();
        let digits = line_count.max(10).to_string().len().max(2);
        let gutter_w = if self.state.show_line_numbers {
            (digits as f32 * char_w) + 36.0
        } else {
            16.0
        };
        let minimap_w = if self.state.show_minimap && rect.width() > 340.0 {
            76.0
        } else {
            0.0
        };
        let scrollbar_w = 10.0;

        let gutter_rect =
            Rect::from_min_max(rect.min, Pos2::new(rect.min.x + gutter_w, rect.max.y));
        let minimap_rect =
            Rect::from_min_max(Pos2::new(rect.max.x - minimap_w, rect.min.y), rect.max);
        let code_rect = Rect::from_min_max(
            Pos2::new(gutter_rect.max.x, rect.min.y),
            Pos2::new(minimap_rect.min.x - scrollbar_w, rect.max.y - scrollbar_w),
        );
        let vscroll_rect = Rect::from_min_max(
            Pos2::new(code_rect.max.x, rect.min.y),
            Pos2::new(minimap_rect.min.x, code_rect.max.y),
        );
        let hscroll_rect = Rect::from_min_max(
            Pos2::new(code_rect.min.x, code_rect.max.y),
            Pos2::new(code_rect.max.x, rect.max.y),
        );

        let initial_max_scroll_y = calc_max_scroll_y(line_count, row_h, code_rect.height());

        // Ensure galley cache matches current formatting before pointer hit-testing
        let pre_g_key = (
            self.buffer.version,
            self.state.font_size.to_bits(),
            self.theme.kind,
            self.state.tab_size,
            self.state.render_whitespace,
            self.syntax.syntax_set().is_some(),
        );
        if self.state.galley_key != pre_g_key {
            self.state.galley_key = pre_g_key;
            self.state.galley_cache.clear();
            self.state.galley_lru.clear();
        }

        // Update diff & minimap metrics immediately for small files or initial open, debounced 150ms on large files while typing
        let needs_diff = self.state.cached_diff_version != self.buffer.version;
        let needs_mm =
            self.state.show_minimap && self.state.cached_minimap_version != self.buffer.version;
        if needs_diff || needs_mm {
            let run_now = line_count <= 350
                || self.state.cached_diff_version == 0
                || self
                    .state
                    .heavy_sync_due
                    .is_some_and(|due| Instant::now() >= due);
            if run_now {
                self.state.heavy_sync_due = None;
                if needs_diff {
                    self.state.cached_diff_marks = self.buffer.line_diff_marks();
                    self.state.cached_diff_version = self.buffer.version;
                }
                if needs_mm {
                    self.state.cached_minimap_metrics =
                        self.buffer.compute_minimap_metrics(MINIMAP_CAP_LINES);
                    self.state.cached_minimap_version = self.buffer.version;
                }
            } else {
                if self.state.heavy_sync_due.is_none() {
                    self.state.heavy_sync_due =
                        Some(Instant::now() + std::time::Duration::from_millis(150));
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(160));
            }
        } else {
            self.state.heavy_sync_due = None;
        }

        let editor_interact_rect =
            Rect::from_min_max(rect.min, Pos2::new(code_rect.max.x, code_rect.max.y));
        let response = ui.interact(editor_interact_rect, self.id, Sense::click_and_drag());
        if self.state.request_editor_focus {
            self.state.request_editor_focus = false;
            response.request_focus();
            self.state.last_cursor_activity = Instant::now();
        }
        if response.hovered() {
            ui.set_cursor_icon(CursorIcon::Text);
        }

        // Cached regex Find matches (zero allocation on idle/scroll)
        let find_matches: Arc<[(Position, Position)]> =
            if self.state.find.open && !self.state.find.query.is_empty() {
                let key = (
                    self.buffer.version,
                    self.state.find.query.clone(),
                    self.state.find.case_sensitive,
                    self.state.find.whole_word,
                    self.state.find.use_regex,
                );
                if self.state.cached_find_key.as_ref() != Some(&key) {
                    self.state.cached_find_matches =
                        self.buffer.find_matches(&key.1, key.2, key.3, key.4).into();
                    self.state.cached_find_key = Some(key);
                }
                Arc::clone(&self.state.cached_find_matches)
            } else {
                if !self.state.find.open && self.state.cached_find_key.is_some() {
                    self.state.cached_find_key = None;
                    self.state.cached_find_matches = Arc::from([]);
                }
                Arc::from([])
            };

        // Raw MouseWheel scroll & Ctrl+Wheel zoom (avoids egui double-smoothing overshoot)
        let pointer_in_editor = !self.modal_open
            && ui.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|p| editor_interact_rect.contains(p) || minimap_rect.contains(p))
            });
        if pointer_in_editor {
            let (wheel_delta, modifiers) = ui.input(|i| {
                let mut sum = Vec2::ZERO;
                for ev in &i.events {
                    if let Event::MouseWheel { unit, delta, .. } = ev {
                        let scaled = match unit {
                            MouseWheelUnit::Point => *delta,
                            MouseWheelUnit::Line => {
                                vec2(delta.x * char_w * 3.0, delta.y * row_h * 1.25)
                            }
                            MouseWheelUnit::Page => vec2(
                                delta.x * code_rect.width() * 0.85,
                                delta.y * code_rect.height() * 0.85,
                            ),
                        };
                        sum += scaled;
                    }
                }
                (sum, i.modifiers)
            });
            if wheel_delta != Vec2::ZERO {
                if modifiers.ctrl {
                    let delta = if wheel_delta.y > 0.0 { 1 } else { -1 };
                    action = EditorAction::FontSizeChanged(delta);
                } else if modifiers.shift {
                    let tx = (self.state.scroll_x_spring.target - (wheel_delta.y + wheel_delta.x))
                        .max(0.0);
                    self.state.scroll_x_spring.set_target(tx);
                } else {
                    let ty = (self.state.scroll_y_spring.target - wheel_delta.y)
                        .clamp(0.0, initial_max_scroll_y);
                    let tx = (self.state.scroll_x_spring.target - wheel_delta.x).max(0.0);
                    self.state.scroll_y_spring.set_target(ty);
                    self.state.scroll_x_spring.set_target(tx);
                }
            }
        }

        // Pointer interactions on code canvas ONLY (never act on keyboard FAKE_PRIMARY_CLICKED for Space/Enter!)
        let click_primary = response.clicked_by(PointerButton::Primary);
        let drag_start = response.drag_started_by(PointerButton::Primary);
        let double_click = response.double_clicked_by(PointerButton::Primary);
        let triple_click = response.triple_clicked_by(PointerButton::Primary);
        if !self.modal_open && (click_primary || drag_start || double_click || triple_click) {
            ui.memory_mut(|m| m.request_focus(self.id));
            self.state.last_cursor_activity = Instant::now();
            self.state.suggest.open = false;

            if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && editor_interact_rect.contains(pos)
            {
                let text_pos = screen_to_buffer_pos(
                    pos,
                    code_rect,
                    self.state.scroll_x,
                    self.state.scroll_y,
                    char_w,
                    row_h,
                    self.state.tab_size,
                    self.buffer,
                    &self.state.galley_cache,
                );
                let mods = ui.input(|i| i.modifiers);
                if triple_click {
                    self.buffer.select_line(text_pos.line);
                } else if double_click {
                    self.buffer.select_word_at(text_pos);
                } else if mods.alt && click_primary {
                    self.buffer.add_cursor_at(text_pos);
                } else if mods.shift && click_primary {
                    let anchor = self.buffer.primary_cursor().anchor;
                    self.buffer
                        .set_single_cursor(Selection::new(anchor, text_pos));
                } else if drag_start || click_primary {
                    self.buffer.set_single_cursor(Selection::caret(text_pos));
                    if drag_start {
                        self.state.dragging_selection = true;
                    }
                }
            }
        }

        if self.state.dragging_selection {
            if ui.input(|i| i.pointer.primary_down()) {
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    let text_pos = screen_to_buffer_pos(
                        pos,
                        code_rect,
                        self.state.scroll_x,
                        self.state.scroll_y,
                        char_w,
                        row_h,
                        self.state.tab_size,
                        self.buffer,
                        &self.state.galley_cache,
                    );
                    let anchor = self.buffer.primary_cursor().anchor;
                    self.buffer
                        .set_single_cursor(Selection::new(anchor, text_pos));
                    if pos.y < code_rect.min.y + 16.0 {
                        let ty = (self.state.scroll_y_spring.target - row_h * 1.4).max(0.0);
                        self.state.scroll_y_spring.set_target(ty);
                    } else if pos.y > code_rect.max.y - 16.0 {
                        let ty = (self.state.scroll_y_spring.target + row_h * 1.4)
                            .min(initial_max_scroll_y);
                        self.state.scroll_y_spring.set_target(ty);
                    }
                }
            } else {
                self.state.dragging_selection = false;
            }
        }

        let prev_version = self.buffer.version;

        // Right-click context menu
        response.context_menu(|ui| {
            if ui
                .button("Cut                               Ctrl+X")
                .clicked()
            {
                let txt = self.buffer.selected_text();
                ui.ctx().copy_text(txt);
                if self.buffer.has_non_empty_selection() {
                    self.buffer.delete();
                } else {
                    self.buffer.delete_lines();
                }
                action = EditorAction::Modified;
                ui.close();
            }
            if ui
                .button("Copy                              Ctrl+C")
                .clicked()
            {
                let txt = self.buffer.selected_text();
                ui.ctx().copy_text(txt);
                ui.close();
            }
            if ui
                .button("Paste                             Ctrl+V")
                .clicked()
            {
                if let Some(txt) = read_clipboard_text() {
                    self.buffer.insert_text(&txt, false);
                    action = EditorAction::Modified;
                }
                ui.close();
            }
            ui.separator();
            if ui
                .button("Select All                        Ctrl+A")
                .clicked()
            {
                self.buffer.select_all();
                ui.close();
            }
            if ui
                .button("Toggle Line Comment               Ctrl+/")
                .clicked()
            {
                let prefix = self.syntax.comment_prefix(self.buffer.path.as_deref());
                self.buffer.toggle_line_comment(prefix);
                action = EditorAction::Modified;
                ui.close();
            }
            ui.separator();
            if ui
                .button("Find                              Ctrl+F")
                .clicked()
            {
                self.state.find.open = true;
                self.state.find.focus_input = true;
                self.state.find.opened_at = Instant::now();
                ui.close();
            }
            if ui
                .button("Command Palette...           Ctrl+Shift+P")
                .clicked()
            {
                action = EditorAction::OpenCommandPalette;
                ui.close();
            }
        });

        // Keyboard input when focused & no global modal open
        let win_focused = ui.input(|i| i.focused);
        let has_focus = !self.modal_open && ui.memory(|m| m.has_focus(self.id));
        let mut cursor_moved = false;
        if has_focus {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });

            let events = ui.input(|i| i.events.clone());
            let mut typed_ident = false;
            let mut find_jump_dir: Option<i32> = None;

            for ev in events {
                match ev {
                    Event::Copy => {
                        let text = self.buffer.selected_text();
                        ui.ctx().copy_text(text);
                    }
                    Event::Cut => {
                        let text = self.buffer.selected_text();
                        ui.ctx().copy_text(text);
                        if self.buffer.has_non_empty_selection() {
                            self.buffer.delete();
                        } else {
                            self.buffer.delete_lines();
                        }
                        cursor_moved = true;
                    }
                    Event::Paste(text) => {
                        self.buffer.insert_text(&text, false);
                        cursor_moved = true;
                    }
                    Event::Text(text) => {
                        let mod_ctrl = ui.input(|i| {
                            (i.modifiers.ctrl && !i.modifiers.alt) || i.modifiers.mac_cmd
                        });
                        if !mod_ctrl && !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                            let is_word = text.chars().all(is_word_char);
                            self.buffer.insert_text(&text, self.state.auto_close_pairs);
                            cursor_moved = true;
                            if is_word {
                                if self.state.suggest.open {
                                    typed_ident = true;
                                }
                            } else {
                                self.state.suggest.open = false;
                            }
                        }
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        if self.state.suggest.open && !self.state.suggest.items.is_empty() {
                            match key {
                                Key::ArrowDown => {
                                    self.state.suggest.selected = (self.state.suggest.selected + 1)
                                        % self.state.suggest.items.len();
                                    self.state.suggest.user_navigated = true;
                                    continue;
                                }
                                Key::ArrowUp => {
                                    self.state.suggest.selected = self
                                        .state
                                        .suggest
                                        .selected
                                        .checked_sub(1)
                                        .unwrap_or(self.state.suggest.items.len() - 1);
                                    self.state.suggest.user_navigated = true;
                                    continue;
                                }
                                Key::Tab
                                    if !modifiers.shift && !modifiers.ctrl && !modifiers.alt =>
                                {
                                    self.accept_suggestion();
                                    cursor_moved = true;
                                    continue;
                                }
                                Key::Enter
                                    if !modifiers.shift
                                        && !modifiers.ctrl
                                        && self.state.suggest.user_navigated =>
                                {
                                    self.accept_suggestion();
                                    cursor_moved = true;
                                    continue;
                                }
                                Key::Enter => {
                                    self.state.suggest.open = false;
                                }
                                Key::Escape => {
                                    self.state.suggest.open = false;
                                    self.state.suggest.dismissed_at_version = self.buffer.version;
                                    continue;
                                }
                                _ => {}
                            }
                        }

                        if key == Key::F3 && self.state.find.open && !find_matches.is_empty() {
                            find_jump_dir = Some(if modifiers.shift { -1 } else { 1 });
                            continue;
                        }

                        let key_prev_ver = self.buffer.version;
                        if self.handle_key_command(
                            key,
                            modifiers,
                            &mut cursor_moved,
                            (code_rect.height() / row_h).floor().max(1.0) as usize,
                        ) && self.buffer.version != key_prev_ver
                            && key == Key::Backspace
                            && self.state.suggest.open
                        {
                            typed_ident = true;
                        }
                    }
                    _ => {}
                }
            }

            if let Some(dir) = find_jump_dir
                && !find_matches.is_empty()
            {
                if dir < 0 {
                    self.state.find.current_match_idx = self
                        .state
                        .find
                        .current_match_idx
                        .checked_sub(1)
                        .unwrap_or(find_matches.len() - 1);
                } else {
                    self.state.find.current_match_idx =
                        (self.state.find.current_match_idx + 1) % find_matches.len();
                }
                let (ms, me) = find_matches[self.state.find.current_match_idx];
                self.buffer.set_single_cursor(Selection::new(ms, me));
                self.state
                    .scroll_to_line(ms.line, row_h, code_rect.height());
            }

            if typed_ident {
                self.update_suggestions(false);
            } else if cursor_moved && self.buffer.version == prev_version {
                self.state.suggest.open = false;
            }

            if cursor_moved {
                self.state.last_cursor_activity = Instant::now();
            }
        }
        if !self.state.suggest.open && !self.state.suggest.items.is_empty() {
            self.state.suggest.items = Vec::new();
        }

        let edited_this_frame = self.buffer.version != prev_version;
        if edited_this_frame {
            action = EditorAction::Modified;
        }

        // Invalidate galley cache ONLY if formatting/version/theme/font changed
        let g_key = (
            self.buffer.version,
            self.state.font_size.to_bits(),
            self.theme.kind,
            self.state.tab_size,
            self.state.render_whitespace,
            self.syntax.syntax_set().is_some(),
        );
        if self.state.galley_key != g_key {
            self.state.galley_key = g_key;
            self.state.galley_cache.clear();
            self.state.galley_lru.clear();
        }

        // Recompute bounds AFTER all edits (prevents 1-frame scroll clip on Enter at bottom of page!)
        let line_count = self.buffer.line_count();
        let max_scroll_y = calc_max_scroll_y(line_count, row_h, code_rect.height());

        if let Some(target_y) = self.state.target_scroll_y.take() {
            let clamped = target_y.clamp(0.0, max_scroll_y);
            if self.state.smooth_animations {
                self.state.scroll_y_spring.set_target(clamped);
            } else {
                self.state.scroll_y_spring.snap_to(clamped);
            }
        }

        let prim_head = self.buffer.primary_cursor().head;
        let prim_key = (
            self.buffer.version,
            prim_head,
            size_bits,
            self.theme.kind,
            self.state.tab_size,
            self.state.render_whitespace,
            self.syntax.syntax_set().is_some(),
        );
        let prim_local_x = if let Some((ck, cx)) = self.state.cached_prim_caret_x
            && ck == prim_key
        {
            cx
        } else {
            let prim_line_text = self.buffer.line_text(prim_head.line);
            let prim_galley = self.line_galley(ui.painter(), prim_head.line, &mono_font);
            let x = exact_line_local_x(
                prim_galley.as_deref(),
                &prim_line_text,
                prim_head.col,
                self.state.tab_size,
                char_w,
            );
            self.state.cached_prim_caret_x = Some((prim_key, x));
            x
        };

        if edited_this_frame || (has_focus && cursor_moved) {
            self.state.ensure_cursor_visible_x(
                prim_head.line,
                prim_local_x,
                char_w,
                row_h,
                code_rect,
                max_scroll_y,
            );
        }

        // Advance smooth scroll springs (zero CPU once settled!)
        self.state.scroll_y_spring.target =
            self.state.scroll_y_spring.target.clamp(0.0, max_scroll_y);
        if self.state.smooth_animations {
            let moving_y = self.state.scroll_y_spring.step(dt);
            let moving_x = self.state.scroll_x_spring.step(dt);
            self.state.scroll_y = self.state.scroll_y_spring.value.clamp(0.0, max_scroll_y);
            self.state.scroll_x = self.state.scroll_x_spring.value.max(0.0);
            if moving_y || moving_x {
                ui.ctx().request_repaint();
            }
        } else {
            self.state.scroll_y = self.state.scroll_y_spring.target.clamp(0.0, max_scroll_y);
            self.state.scroll_x = self.state.scroll_x_spring.target.max(0.0);
            self.state.scroll_y_spring.snap_to(self.state.scroll_y);
            self.state.scroll_x_spring.snap_to(self.state.scroll_x);
        }

        // Compute visible window
        let first_line = (self.state.scroll_y / row_h).floor().max(0.0) as usize;
        let visible_lines = (code_rect.height() / row_h).ceil() as usize + 2;
        let last_line = (first_line + visible_lines).min(line_count);

        // Pre-build/fetch exact shaped galleys for visible lines & measure true max content width
        let mut visible_galleys: Vec<Option<Arc<Galley>>> =
            Vec::with_capacity(last_line.saturating_sub(first_line));
        let mut max_content_w = prim_local_x;
        for l in first_line..last_line {
            let g = self.line_galley(ui.painter(), l, &mono_font);
            if let Some(ref gal) = g {
                max_content_w = max_content_w.max(gal.size().x);
            }
            visible_galleys.push(g);
        }
        let max_scroll_x = if max_content_w > (code_rect.width() - char_w * 4.0).max(0.0) {
            (max_content_w + char_w * 6.0 - code_rect.width()).max(0.0)
        } else {
            0.0
        };
        self.state.scroll_x_spring.target =
            self.state.scroll_x_spring.target.clamp(0.0, max_scroll_x);
        self.state.scroll_x = self.state.scroll_x.clamp(0.0, max_scroll_x);

        let painter = ui.painter().with_clip_rect(code_rect);
        let gutter_painter = ui.painter().with_clip_rect(gutter_rect);

        // Soft rounded active line highlight pill
        let prim_cursor = self.buffer.primary_cursor();
        let prim_line = prim_cursor.head.line;
        if prim_line >= first_line && prim_line < last_line {
            let y = code_rect.min.y + prim_line as f32 * row_h - self.state.scroll_y;
            let row_rect = Rect::from_min_max(
                Pos2::new(code_rect.min.x + 2.0, y + 1.0),
                Pos2::new(code_rect.max.x - 4.0, y + row_h - 1.0),
            );
            painter.rect_filled(
                row_rect,
                CornerRadius::same(5),
                self.theme.editor_line_highlight,
            );
        }

        // Cached matching bracket check & word occurrence highlights (zero alloc on idle/pulse frames)
        let bracket_key = (self.buffer.version, prim_cursor.head);
        if self.state.cached_bracket_key != Some(bracket_key) {
            self.state.cached_bracket = self.buffer.matching_bracket();
            self.state.cached_bracket_key = Some(bracket_key);
        }
        let bracket_pair = self.state.cached_bracket;

        let word_hl_key = (self.buffer.version, prim_cursor, first_line, last_line);
        if self.state.cached_word_hl_key != Some(word_hl_key) {
            self.state.cached_word_hl = self.compute_word_highlights(first_line, last_line).into();
            self.state.cached_word_hl_key = Some(word_hl_key);
        }
        let word_highlights = Arc::clone(&self.state.cached_word_hl);

        let active_find_idx = self
            .state
            .find
            .current_match_idx
            .min(find_matches.len().saturating_sub(1));

        let ln_key = (
            size_bits,
            self.theme.editor_line_number_fg,
            self.theme.editor_line_number_active_fg,
        );
        if self.state.line_num_key != ln_key {
            self.state.line_num_key = ln_key;
            self.state.line_num_cache.clear();
        }
        let has_file_diags = self
            .diagnostics
            .iter()
            .any(|d| self.buffer.path.as_deref() == Some(d.path.as_path()));
        let show_secondary_carets =
            has_focus && self.is_focused_group && self.buffer.cursors.len() > 1;

        for line_idx in first_line..last_line {
            let y = code_rect.min.y + line_idx as f32 * row_h - self.state.scroll_y;
            let line_gal = visible_galleys
                .get(line_idx - first_line)
                .and_then(|g| g.as_deref());

            // 1. Gutter line numbers (cached Galley avoids per-frame String/glyph shaping) & diff markers
            if self.state.show_line_numbers {
                let is_active = line_idx == prim_line;
                let num_col = if is_active {
                    self.theme.editor_line_number_active_fg
                } else {
                    self.theme.editor_line_number_fg
                };
                let ln_gal = self.line_num_galley(
                    &gutter_painter,
                    line_idx + 1,
                    is_active,
                    &mono_font,
                    num_col,
                );
                let gx = gutter_rect.max.x - 14.0 - ln_gal.size().x;
                let gy = y + (row_h - ln_gal.size().y) * 0.5;
                gutter_painter.galley(Pos2::new(gx, gy), ln_gal, num_col);
            }

            if let Some(&diff_kind) = self.state.cached_diff_marks.get(line_idx) {
                let gx = gutter_rect.max.x - 5.0;
                match diff_kind {
                    LineDiffKind::Unchanged => {}
                    LineDiffKind::Added => {
                        gutter_painter.rect_filled(
                            Rect::from_min_size(Pos2::new(gx, y + 1.0), vec2(3.0, row_h - 2.0)),
                            CornerRadius::same(2),
                            self.theme.git_added,
                        );
                    }
                    LineDiffKind::Modified => {
                        gutter_painter.rect_filled(
                            Rect::from_min_size(Pos2::new(gx, y + 1.0), vec2(3.0, row_h - 2.0)),
                            CornerRadius::same(2),
                            self.theme.accent,
                        );
                    }
                    LineDiffKind::DeletedBelow => {
                        let pts = vec![
                            Pos2::new(gx - 2.0, y + row_h - 4.0),
                            Pos2::new(gx + 3.0, y + row_h),
                            Pos2::new(gx - 2.0, y + row_h + 3.0),
                        ];
                        gutter_painter.add(egui::Shape::convex_polygon(
                            pts,
                            self.theme.git_deleted,
                            Stroke::NONE,
                        ));
                    }
                }
            }

            // Lazy line string materialization: zero heap allocs on rows without overlays
            let mut line_text_cache: Option<String> = None;

            // 2. Optional indent guides (disabled by default; strictly between nested scopes when enabled)
            if self.state.show_indent_guides {
                let line_text = line_text_cache
                    .get_or_insert_with(|| self.buffer.line_text(line_idx))
                    .as_str();
                let tab_w = self.state.tab_size.max(1);
                let indent_vis = line_text
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .fold(0usize, |acc, c| {
                        if c == '\t' {
                            acc + (tab_w - (acc % tab_w))
                        } else {
                            acc + 1
                        }
                    });
                let guide_cols = if line_text.trim().is_empty() {
                    0
                } else {
                    indent_vis / tab_w
                };
                for g in 1..guide_cols {
                    let gx =
                        code_rect.min.x + 8.0 + (g * tab_w) as f32 * char_w - self.state.scroll_x;
                    if gx >= code_rect.min.x && gx <= code_rect.max.x {
                        painter.vline(
                            gx,
                            y..=(y + row_h),
                            Stroke::new(1.0, self.theme.editor_indent_guide),
                        );
                    }
                }
            }

            // 3. Word occurrence highlights (soft rounded pills)
            for &(hl_line, s_col, e_col) in word_highlights.iter() {
                if hl_line == line_idx {
                    let line_text = line_text_cache
                        .get_or_insert_with(|| self.buffer.line_text(line_idx))
                        .as_str();
                    let x0 = code_x(
                        line_gal,
                        line_text,
                        s_col,
                        self.state.tab_size,
                        char_w,
                        code_rect,
                        self.state.scroll_x,
                    );
                    let x1 = code_x(
                        line_gal,
                        line_text,
                        e_col,
                        self.state.tab_size,
                        char_w,
                        code_rect,
                        self.state.scroll_x,
                    );
                    painter.rect_filled(
                        Rect::from_min_max(Pos2::new(x0, y + 1.0), Pos2::new(x1, y + row_h - 1.0)),
                        CornerRadius::same(4),
                        self.theme.editor_word_highlight_bg,
                    );
                }
            }

            // 4. Find match highlights
            for (m_idx, &(ms, me)) in find_matches.iter().enumerate() {
                if line_idx >= ms.line && line_idx <= me.line {
                    let line_text = line_text_cache
                        .get_or_insert_with(|| self.buffer.line_text(line_idx))
                        .as_str();
                    let sc = if line_idx == ms.line { ms.col } else { 0 };
                    let ec = if line_idx == me.line {
                        me.col
                    } else {
                        line_text.chars().count()
                    };
                    let x0 = code_x(
                        line_gal,
                        line_text,
                        sc,
                        self.state.tab_size,
                        char_w,
                        code_rect,
                        self.state.scroll_x,
                    );
                    let x1 = code_x(
                        line_gal,
                        line_text,
                        ec,
                        self.state.tab_size,
                        char_w,
                        code_rect,
                        self.state.scroll_x,
                    );
                    let bg = if m_idx == active_find_idx {
                        self.theme.editor_find_match_active_bg
                    } else {
                        self.theme.editor_find_match_bg
                    };
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x0, y + 1.0),
                            Pos2::new(x1.max(x0 + 3.0), y + row_h - 1.0),
                        ),
                        CornerRadius::same(4),
                        bg,
                    );
                }
            }

            // 5. Rounded Selection Highlights
            for sel in &self.buffer.cursors {
                if sel.is_empty() {
                    continue;
                }
                let (s, e) = sel.ordered();
                if line_idx >= s.line && line_idx <= e.line {
                    let line_text = line_text_cache
                        .get_or_insert_with(|| self.buffer.line_text(line_idx))
                        .as_str();
                    let sc = if line_idx == s.line { s.col } else { 0 };
                    let ec = if line_idx == e.line {
                        e.col
                    } else {
                        line_text.chars().count()
                    };
                    let x0 = code_x(
                        line_gal,
                        line_text,
                        sc,
                        self.state.tab_size,
                        char_w,
                        code_rect,
                        self.state.scroll_x,
                    );
                    let mut x1 = code_x(
                        line_gal,
                        line_text,
                        ec,
                        self.state.tab_size,
                        char_w,
                        code_rect,
                        self.state.scroll_x,
                    );
                    if line_idx < e.line {
                        x1 += char_w * 0.65;
                    }
                    if x1 > x0 {
                        painter.rect_filled(
                            Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + row_h)),
                            CornerRadius::same(4),
                            self.theme.editor_selection_bg,
                        );
                    }
                }
            }

            // 6. Matching bracket boxes
            if let Some((b1, b2)) = bracket_pair {
                for b in [b1, b2] {
                    if b.line == line_idx {
                        let line_text = line_text_cache
                            .get_or_insert_with(|| self.buffer.line_text(line_idx))
                            .as_str();
                        let x0 = code_x(
                            line_gal,
                            line_text,
                            b.col,
                            self.state.tab_size,
                            char_w,
                            code_rect,
                            self.state.scroll_x,
                        );
                        let b_rect =
                            Rect::from_min_size(Pos2::new(x0, y + 1.0), vec2(char_w, row_h - 2.0));
                        painter.rect(
                            b_rect,
                            CornerRadius::same(4),
                            self.theme.editor_bracket_match_bg,
                            Stroke::new(1.0, self.theme.editor_bracket_match_border),
                            StrokeKind::Inside,
                        );
                    }
                }
            }

            // 7. Cached Syntax-highlighted Galley
            if let Some(galley) = visible_galleys
                .get(line_idx - first_line)
                .and_then(|g| g.as_ref())
            {
                let text_y = y + (row_h - galley.size().y) * 0.5;
                painter.galley(
                    Pos2::new(code_rect.min.x + 8.0 - self.state.scroll_x, text_y),
                    Arc::clone(galley),
                    self.theme.editor_fg,
                );
            }

            // 8. Diagnostic squiggles (only scanned when current file has diagnostics)
            if has_file_diags {
                for diag in self.diagnostics {
                    if diag.line == line_idx
                        && self.buffer.path.as_deref() == Some(diag.path.as_path())
                    {
                        let line_text = line_text_cache
                            .get_or_insert_with(|| self.buffer.line_text(line_idx))
                            .as_str();
                        let sq_col = match diag.severity {
                            DiagnosticSeverity::Error => self.theme.error_fg,
                            DiagnosticSeverity::Warning => self.theme.warning_fg,
                            DiagnosticSeverity::Info => self.theme.info_fg,
                        };
                        let char_total = line_text.chars().count();
                        let start_c = diag.col.min(char_total);
                        let extra = line_text
                            .chars()
                            .skip(start_c + 1)
                            .take_while(|&c| is_word_char(c))
                            .count();
                        let end_c = (start_c + 1 + extra).min(char_total);
                        let x0 = code_x(
                            line_gal,
                            line_text,
                            start_c,
                            self.state.tab_size,
                            char_w,
                            code_rect,
                            self.state.scroll_x,
                        );
                        let x1 = code_x(
                            line_gal,
                            line_text,
                            end_c,
                            self.state.tab_size,
                            char_w,
                            code_rect,
                            self.state.scroll_x,
                        )
                        .max(x0 + char_w * 2.0);
                        paint_squiggle(&painter, x0, x1, y + row_h - 2.0, sq_col);
                    }
                }
            }

            // Paint secondary carets directly without allocating for primary caret
            if show_secondary_carets {
                for sel in self.buffer.cursors.iter().skip(1) {
                    if sel.head.line == line_idx {
                        let line_text = line_text_cache
                            .get_or_insert_with(|| self.buffer.line_text(line_idx))
                            .as_str();
                        let vis_x = exact_line_local_x(
                            line_gal,
                            line_text,
                            sel.head.col,
                            self.state.tab_size,
                            char_w,
                        );
                        let cx = code_rect.min.x + 8.0 + vis_x - self.state.scroll_x;
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(cx, y + 2.0), vec2(2.2, row_h - 4.0)),
                            CornerRadius::same(2),
                            self.theme.editor_cursor,
                        );
                    }
                }
            }
        }

        // Crisp immediate caret snap during active edits, silky glide on navigation
        if has_focus && self.is_focused_group {
            let (tx, ty) = (prim_local_x, prim_head.line as f32 * row_h);

            if edited_this_frame || !self.state.caret_spring_init || !self.state.smooth_animations {
                self.state.caret_x_spring.snap_to(tx);
                self.state.caret_y_spring.snap_to(ty);
                self.state.caret_spring_init = true;
            } else {
                self.state.caret_x_spring.set_target(tx);
                self.state.caret_y_spring.set_target(ty);
            }

            let caret_moving = self.state.smooth_animations
                && (self.state.caret_x_spring.step(dt) | self.state.caret_y_spring.step(dt));

            let elapsed = self.state.last_cursor_activity.elapsed().as_secs_f32();
            let alpha = if elapsed < 0.45 || elapsed >= 8.0 {
                1.0
            } else {
                0.55 + 0.45 * (elapsed * 5.2).cos()
            };

            let draw_x =
                code_rect.min.x + 8.0 + self.state.caret_x_spring.value - self.state.scroll_x;
            let draw_y = code_rect.min.y + self.state.caret_y_spring.value - self.state.scroll_y;
            if draw_y + row_h >= code_rect.min.y && draw_y <= code_rect.max.y {
                let caret_col = self.theme.editor_cursor.gamma_multiply(alpha);
                let glow_col = self.theme.accent.gamma_multiply(alpha * 0.25);
                let caret_rect =
                    Rect::from_min_size(Pos2::new(draw_x, draw_y + 2.0), vec2(2.4, row_h - 4.0));
                painter.rect_filled(caret_rect.expand(1.2), CornerRadius::same(3), glow_col);
                painter.rect_filled(caret_rect, CornerRadius::same(2), caret_col);
            }

            if caret_moving {
                ui.ctx().request_repaint();
            } else if win_focused && elapsed < 8.0 {
                // Smooth pulse cadence during active 8s focused window only, then zero wakeups when idle or unfocused!
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(55));
            }
        }

        // Fast zero-alloc Minimap
        if minimap_w > 0.0 {
            self.paint_minimap(
                ui,
                minimap_rect,
                code_rect,
                row_h,
                max_scroll_y,
                &find_matches,
            );
        }

        // Rounded floating Scrollbars
        self.paint_scrollbars(
            ui,
            vscroll_rect,
            hscroll_rect,
            code_rect,
            max_scroll_y,
            max_scroll_x,
        );

        // Floating Liquid Glass Find & Replace capsule
        if self.state.find.open {
            let find_anchor = Pos2::new(minimap_rect.min.x - 16.0, rect.min.y + 8.0);
            if self.paint_find_widget(ui, find_anchor, &find_matches, code_rect, row_h) {
                action = EditorAction::Modified;
            }
        }

        // Floating Suggest / Autocomplete Liquid Glass popup
        if self.state.suggest.open && !self.state.suggest.items.is_empty() && has_focus {
            let prim = self.buffer.primary_cursor().head;
            let ltxt = self.buffer.line_text(prim.line);
            let lgal = self.state.galley_cache.get(&prim.line).map(|g| g.as_ref());
            let cx = code_x(
                lgal,
                &ltxt,
                self.state.suggest.word_start.col,
                self.state.tab_size,
                char_w,
                code_rect,
                self.state.scroll_x,
            );
            let cy = code_rect.min.y + (prim.line + 1) as f32 * row_h - self.state.scroll_y;
            if self.paint_suggest_popup(ui, Pos2::new(cx, cy), code_rect) {
                action = EditorAction::Modified;
            }
        }

        action
    }

    fn line_num_galley(
        &mut self,
        painter: &egui::Painter,
        line_num_1based: usize,
        is_active: bool,
        mono_font: &FontId,
        color: Color32,
    ) -> Arc<Galley> {
        let key = (line_num_1based, is_active);
        if let Some(cached) = self.state.line_num_cache.get(&key) {
            return Arc::clone(cached);
        }
        let g = painter.layout_no_wrap(line_num_1based.to_string(), mono_font.clone(), color);
        if self.state.line_num_cache.len() >= 128 {
            self.state.line_num_cache.clear();
        }
        self.state.line_num_cache.insert(key, Arc::clone(&g));
        g
    }

    fn line_galley(
        &mut self,
        painter: &egui::Painter,
        line_idx: usize,
        mono_font: &FontId,
    ) -> Option<Arc<Galley>> {
        if let Some(cached) = self.state.galley_cache.get(&line_idx) {
            return Some(Arc::clone(cached));
        }
        if self.buffer.line_len(line_idx) == 0 {
            return None;
        }
        let line_text = self.buffer.line_text(line_idx);
        if self.syntax.syntax_set().is_none()
            && self
                .syntax
                .needs_syntect_for_path(self.buffer.path.as_deref())
        {
            SyntaxEngine::spawn_background_loader(painter.ctx().clone());
        }
        let spans = self.state.highlight_cache.get_line_spans(
            self.syntax,
            self.theme,
            self.buffer.path.as_deref(),
            self.buffer.version,
            line_idx,
            self.buffer.line_count(),
            &|idx| self.buffer.line_text(idx),
        );
        let shaped_line: std::borrow::Cow<'_, str> = if line_text.len() > MAX_LINE_SHAPED_BYTES {
            let mut end = MAX_LINE_SHAPED_BYTES;
            while end > 0 && !line_text.is_char_boundary(end) {
                end -= 1;
            }
            std::borrow::Cow::Owned(format!("{} ...", &line_text[..end]))
        } else {
            std::borrow::Cow::Borrowed(&line_text)
        };
        let job = build_line_layout_job(
            &shaped_line,
            &spans,
            mono_font.clone(),
            self.theme.editor_fg,
            self.state.tab_size,
            self.state.render_whitespace,
        );
        let g = painter.layout_job(job);
        if self.state.galley_cache.len() >= MAX_GALLEY_CACHE
            && let Some(evict) = self.state.galley_lru.pop_front()
        {
            self.state.galley_cache.remove(&evict);
        }
        self.state.galley_lru.push_back(line_idx);
        self.state.galley_cache.insert(line_idx, Arc::clone(&g));
        Some(g)
    }

    fn handle_key_command(
        &mut self,
        key: Key,
        mods: Modifiers,
        cursor_moved: &mut bool,
        page_rows: usize,
    ) -> bool {
        let ctrl = mods.ctrl || mods.command;
        let shift = mods.shift;
        let alt = mods.alt;

        // Global workbench shortcuts are owned cleanly by app.rs so they never double-fire
        if (ctrl
            && matches!(
                key,
                Key::S
                    | Key::P
                    | Key::G
                    | Key::B
                    | Key::J
                    | Key::N
                    | Key::O
                    | Key::W
                    | Key::Backslash
                    | Key::Comma
                    | Key::Backtick
                    | Key::Tab
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Equals
                    | Key::Plus
                    | Key::Minus
                    | Key::Num1
                    | Key::Num2
            ))
            || (ctrl && shift && matches!(key, Key::E | Key::F | Key::D | Key::X))
            || matches!(key, Key::F1 | Key::F5)
        {
            return false;
        }

        match key {
            Key::F if ctrl && !shift => {
                self.state.find.open = true;
                self.state.find.replace_open = false;
                self.state.find.focus_input = true;
                self.state.find.opened_at = Instant::now();
                let sel = self.buffer.selected_text();
                if self.buffer.has_non_empty_selection() && !sel.contains('\n') {
                    self.state.find.query = sel;
                }
                true
            }
            Key::H if ctrl => {
                self.state.find.open = true;
                self.state.find.replace_open = true;
                self.state.find.focus_input = true;
                self.state.find.opened_at = Instant::now();
                true
            }
            Key::Space if ctrl => {
                self.update_suggestions(true);
                true
            }
            Key::Z if ctrl && !shift => {
                self.buffer.undo();
                *cursor_moved = true;
                true
            }
            Key::Z if ctrl && shift => {
                self.buffer.redo();
                *cursor_moved = true;
                true
            }
            Key::Y if ctrl => {
                self.buffer.redo();
                *cursor_moved = true;
                true
            }
            Key::A if ctrl => {
                self.buffer.select_all();
                *cursor_moved = true;
                true
            }
            Key::D if ctrl && !shift => {
                self.buffer.add_next_occurrence();
                *cursor_moved = true;
                true
            }
            Key::L if ctrl && !shift => {
                let line = self.buffer.primary_cursor().head.line;
                self.buffer.select_line(line);
                *cursor_moved = true;
                true
            }
            Key::Slash if ctrl => {
                let prefix = self.syntax.comment_prefix(self.buffer.path.as_deref());
                self.buffer.toggle_line_comment(prefix);
                *cursor_moved = true;
                true
            }
            Key::K if ctrl && shift => {
                self.buffer.delete_lines();
                *cursor_moved = true;
                true
            }
            Key::CloseBracket if ctrl => {
                self.buffer
                    .indent(self.state.tab_size, self.state.insert_spaces);
                *cursor_moved = true;
                true
            }
            Key::OpenBracket if ctrl => {
                self.buffer.outdent(self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::ArrowUp if alt && !ctrl && !shift => {
                self.buffer.move_lines_up();
                *cursor_moved = true;
                true
            }
            Key::ArrowDown if alt && !ctrl && !shift => {
                self.buffer.move_lines_down();
                *cursor_moved = true;
                true
            }
            Key::ArrowDown if alt && shift => {
                self.buffer.duplicate_lines_down();
                *cursor_moved = true;
                true
            }
            Key::ArrowLeft => {
                let m = if ctrl { Motion::WordLeft } else { Motion::Left };
                self.buffer
                    .move_cursors_with_tab(m, shift, self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::ArrowRight => {
                let m = if ctrl {
                    Motion::WordRight
                } else {
                    Motion::Right
                };
                self.buffer
                    .move_cursors_with_tab(m, shift, self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::ArrowUp => {
                self.buffer
                    .move_cursors_with_tab(Motion::Up, shift, self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::ArrowDown => {
                self.buffer
                    .move_cursors_with_tab(Motion::Down, shift, self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::Home => {
                let m = if ctrl {
                    Motion::DocStart
                } else {
                    Motion::LineStart
                };
                self.buffer
                    .move_cursors_with_tab(m, shift, self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::End => {
                let m = if ctrl {
                    Motion::DocEnd
                } else {
                    Motion::LineEnd
                };
                self.buffer
                    .move_cursors_with_tab(m, shift, self.state.tab_size);
                *cursor_moved = true;
                true
            }
            Key::PageUp => {
                self.buffer.move_cursors_with_tab(
                    Motion::PageUp(page_rows),
                    shift,
                    self.state.tab_size,
                );
                *cursor_moved = true;
                true
            }
            Key::PageDown => {
                self.buffer.move_cursors_with_tab(
                    Motion::PageDown(page_rows),
                    shift,
                    self.state.tab_size,
                );
                *cursor_moved = true;
                true
            }
            Key::Enter if ctrl && shift && !alt => {
                self.buffer
                    .insert_line_above(self.state.tab_size, self.state.insert_spaces);
                *cursor_moved = true;
                true
            }
            Key::Enter if ctrl && !shift && !alt => {
                self.buffer
                    .insert_line_below(self.state.tab_size, self.state.insert_spaces);
                *cursor_moved = true;
                true
            }
            Key::Enter => {
                self.buffer
                    .insert_newline(self.state.tab_size, self.state.insert_spaces);
                *cursor_moved = true;
                true
            }
            Key::Tab => {
                if shift {
                    self.buffer.outdent(self.state.tab_size);
                } else {
                    self.buffer
                        .indent(self.state.tab_size, self.state.insert_spaces);
                }
                *cursor_moved = true;
                true
            }
            Key::Backspace => {
                if ctrl {
                    self.buffer.delete_word_left();
                } else {
                    self.buffer
                        .backspace_with_tab(self.state.tab_size, self.state.insert_spaces);
                }
                *cursor_moved = true;
                true
            }
            Key::Delete => {
                if ctrl {
                    self.buffer.delete_word_right();
                } else {
                    self.buffer.delete();
                }
                *cursor_moved = true;
                true
            }
            Key::Escape => {
                if self.state.find.open {
                    self.state.find.open = false;
                } else if self.buffer.cursors.len() > 1 {
                    let first = self.buffer.primary_cursor();
                    self.buffer.set_single_cursor(Selection::caret(first.head));
                    *cursor_moved = true;
                }
                true
            }
            _ => false,
        }
    }

    fn update_suggestions(&mut self, explicit: bool) {
        let (word_start, prefix) = self.buffer.current_word_prefix();
        if !explicit
            && (prefix.len() < 2 || self.state.suggest.dismissed_at_version == self.buffer.version)
        {
            self.state.suggest.open = false;
            return;
        }
        let ext = self
            .buffer
            .path
            .as_deref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let keywords: &[&str] = match ext.as_str() {
            "cpp" | "cc" | "cxx" | "c++" | "c" | "h" | "hpp" | "hh" => &[
                "std::cout",
                "std::cin",
                "std::endl",
                "std::vector",
                "std::string",
                "std::string_view",
                "std::sort",
                "std::unordered_map",
                "std::map",
                "std::set",
                "std::pair",
                "std::make_pair",
                "std::make_unique",
                "std::make_shared",
                "std::min",
                "std::max",
                "std::swap",
                "std::reverse",
                "std::filesystem",
                "constexpr",
                "consteval",
                "nullptr",
                "namespace",
                "template",
                "typename",
                "concept",
                "requires",
                "noexcept",
                "override",
                "struct",
                "class",
                "return",
                "auto",
                "size_t",
                "int64_t",
                "uint64_t",
                "while",
                "switch",
                "printf",
            ],
            "rs" => &[
                "fn", "pub", "let", "mut", "struct", "enum", "impl", "trait", "match", "if",
                "else", "for", "while", "loop", "return", "use", "mod", "crate", "where", "async",
                "await", "const", "static", "type", "Result", "Option", "String", "Vec", "Arc",
                "Mutex", "println!", "format!", "Some", "None", "Ok", "Err",
            ],
            "py" | "pyw" | "pyi" => &[
                "def",
                "class",
                "import",
                "from",
                "return",
                "async",
                "await",
                "yield",
                "lambda",
                "with",
                "assert",
                "raise",
                "except",
                "finally",
                "isinstance",
                "enumerate",
                "range",
                "len",
                "print",
                "True",
                "False",
                "None",
            ],
            "ts" | "tsx" | "js" | "jsx" => &[
                "function",
                "const",
                "let",
                "interface",
                "type",
                "enum",
                "export",
                "import",
                "async",
                "await",
                "return",
                "class",
                "implements",
                "extends",
                "readonly",
                "Promise",
                "console.log",
                "undefined",
                "null",
                "true",
                "false",
            ],
            _ => &[
                "function", "return", "const", "struct", "class", "if", "else", "for", "while",
                "true", "false",
            ],
        };

        let lower = prefix.to_ascii_lowercase();
        let mut items: Vec<(String, SuggestKind)> = Vec::new();

        for &kw in keywords {
            if (prefix.is_empty() || kw.to_ascii_lowercase().starts_with(&lower)) && kw != prefix {
                let kind = if kw.starts_with("std::")
                    || kw.chars().next().is_some_and(|c| c.is_uppercase())
                {
                    SuggestKind::Type
                } else {
                    SuggestKind::Keyword
                };
                if !items.iter().any(|(w, _)| w == kw) {
                    items.push((kw.to_string(), kind));
                }
            }
        }
        for w in self.buffer.collect_identifiers(200) {
            if (prefix.is_empty() || w.to_ascii_lowercase().contains(&lower))
                && w != prefix
                && !items.iter().any(|(existing, _)| existing == &w)
            {
                let kind = if w.chars().next().is_some_and(|c| c.is_uppercase()) {
                    SuggestKind::Type
                } else {
                    SuggestKind::Word
                };
                items.push((w, kind));
            }
        }
        for w in self.workspace_words.iter().take(150) {
            if (prefix.is_empty() || w.to_ascii_lowercase().starts_with(&lower))
                && w != &prefix
                && !items.iter().any(|(existing, _)| existing == w)
            {
                items.push((w.clone(), SuggestKind::Function));
            }
        }
        items.sort_by_key(|(w, _)| {
            let starts = w.to_ascii_lowercase().starts_with(&lower);
            (!starts, w.len(), w.clone())
        });
        items.truncate(12);

        self.state.suggest.word_start = word_start;
        self.state.suggest.selected = 0;
        self.state.suggest.user_navigated = false;
        if !self.state.suggest.open && !items.is_empty() {
            self.state.suggest.opened_at = Instant::now();
        }
        self.state.suggest.open = !items.is_empty();
        self.state.suggest.items = items;
    }

    fn accept_suggestion(&mut self) {
        let Some((word, _)) = self
            .state
            .suggest
            .items
            .get(self.state.suggest.selected)
            .cloned()
        else {
            self.state.suggest.open = false;
            self.state.suggest.user_navigated = false;
            return;
        };
        let end = self.buffer.primary_cursor().head;
        let start = self.state.suggest.word_start;
        self.buffer.replace_range(start, end, &word);
        let after = Position::new(start.line, start.col + word.chars().count());
        self.buffer.set_single_cursor(Selection::caret(after));
        self.state.suggest.open = false;
        self.state.suggest.user_navigated = false;
    }

    fn compute_word_highlights(
        &self,
        first_line: usize,
        last_line: usize,
    ) -> Vec<(usize, usize, usize)> {
        let prim = self.buffer.primary_cursor();
        if prim.is_empty() || prim.anchor.line != prim.head.line {
            return Vec::new();
        }
        let sel = self.buffer.selected_text();
        if sel.len() < 2 || sel.len() > 64 || !sel.chars().all(is_word_char) {
            return Vec::new();
        }
        let (s, _) = prim.ordered();
        let mut out = Vec::new();
        for l in first_line..last_line {
            let text = self.buffer.line_text(l);
            let mut search_from = 0usize;
            while let Some(rel) = text[search_from..].find(&sel) {
                let b_start = search_from + rel;
                let b_end = b_start + sel.len();
                let before_ok = text[..b_start]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !is_word_char(c));
                let after_ok = text[b_end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !is_word_char(c));
                if before_ok && after_ok {
                    let c_start = text[..b_start].chars().count();
                    let c_end = c_start + sel.chars().count();
                    if !(l == s.line && c_start == s.col) {
                        out.push((l, c_start, c_end));
                    }
                }
                search_from = b_end;
            }
        }
        out
    }

    fn paint_minimap(
        &mut self,
        ui: &mut Ui,
        minimap_rect: Rect,
        code_rect: Rect,
        row_h: f32,
        max_scroll_y: f32,
        find_matches: &[(Position, Position)],
    ) {
        let painter = ui.painter().with_clip_rect(minimap_rect);
        painter.rect_filled(
            minimap_rect,
            CornerRadius::ZERO,
            self.theme.editor_bg.gamma_multiply(0.92),
        );
        painter.vline(
            minimap_rect.min.x,
            minimap_rect.min.y..=minimap_rect.max.y,
            Stroke::new(1.0, self.theme.tab_border),
        );

        let metrics = &self.state.cached_minimap_metrics;
        let line_count = metrics.len().max(1);
        let mm_line_h = 2.4f32;
        let max_mm_lines = (minimap_rect.height() / mm_line_h).floor().max(1.0) as usize;
        let total_h = line_count as f32 * mm_line_h;

        let scroll_ratio = if max_scroll_y > 0.0 {
            self.state.scroll_y / max_scroll_y
        } else {
            0.0
        };
        let mm_scroll = if total_h > minimap_rect.height() {
            scroll_ratio * (total_h - minimap_rect.height())
        } else {
            0.0
        };

        let start_l = (mm_scroll / mm_line_h).floor().max(0.0) as usize;
        let end_l = (start_l + max_mm_lines + 1).min(line_count);
        let base_col = self.theme.editor_fg.gamma_multiply(0.32);

        for l in start_l..end_l {
            let y = minimap_rect.min.y + l as f32 * mm_line_h - mm_scroll;
            if let Some(&(indent, len)) = metrics.get(l)
                && len > 0
            {
                let x0 = minimap_rect.min.x + 6.0 + (indent as f32 * 0.7).min(24.0);
                let w = (len as f32 * 0.65).min((minimap_rect.width() - 10.0).max(2.0));
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(x0, y), vec2(w.max(2.0), 1.5)),
                    CornerRadius::same(1),
                    base_col,
                );
            }
            if let Some(&diff) = self.state.cached_diff_marks.get(l)
                && diff != LineDiffKind::Unchanged
            {
                let dcol = match diff {
                    LineDiffKind::Added => self.theme.git_added,
                    LineDiffKind::Modified => self.theme.accent,
                    LineDiffKind::DeletedBelow => self.theme.git_deleted,
                    LineDiffKind::Unchanged => Color32::TRANSPARENT,
                };
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(minimap_rect.max.x - 4.0, y), vec2(3.0, 2.0)),
                    CornerRadius::same(1),
                    dcol,
                );
            }
        }

        for (ms, _) in find_matches.iter().take(200) {
            let y = minimap_rect.min.y + ms.line as f32 * mm_line_h - mm_scroll;
            if y >= minimap_rect.min.y && y <= minimap_rect.max.y {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(minimap_rect.min.x + 2.0, y),
                        vec2(minimap_rect.width() - 6.0, 2.0),
                    ),
                    CornerRadius::same(1),
                    self.theme.editor_find_match_active_bg,
                );
            }
        }

        let visible_lines = code_rect.height() / row_h;
        let slider_h = (visible_lines * mm_line_h).clamp(18.0, minimap_rect.height());
        let first_visible = self.state.scroll_y / row_h;
        let slider_y = (minimap_rect.min.y + first_visible * mm_line_h - mm_scroll).clamp(
            minimap_rect.min.y,
            (minimap_rect.max.y - slider_h).max(minimap_rect.min.y),
        );
        let slider_rect = Rect::from_min_size(
            Pos2::new(minimap_rect.min.x + 2.0, slider_y),
            vec2(minimap_rect.width() - 4.0, slider_h),
        );

        let mm_resp = ui.interact(
            minimap_rect,
            self.id.with("minimap"),
            Sense::click_and_drag(),
        );
        if mm_resp.hovered() {
            ui.set_cursor_icon(CursorIcon::PointingHand);
        }
        let slider_col = if mm_resp.hovered() || mm_resp.dragged() {
            self.theme.scrollbar_hover_bg.gamma_multiply(0.45)
        } else {
            self.theme.scrollbar_bg.gamma_multiply(0.32)
        };
        painter.rect_filled(slider_rect, CornerRadius::same(5), slider_col);

        if (mm_resp.dragged_by(PointerButton::Primary)
            || mm_resp.clicked_by(PointerButton::Primary))
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let frac = ((p.y - minimap_rect.min.y - slider_h * 0.5)
                / (minimap_rect.height() - slider_h).max(1.0))
            .clamp(0.0, 1.0);
            let target = frac * max_scroll_y;
            if mm_resp.dragged() || !self.state.smooth_animations {
                self.state.scroll_y_spring.snap_to(target);
                self.state.scroll_y = target;
            } else {
                self.state.scroll_y_spring.set_target(target);
            }
        }
    }

    fn paint_scrollbars(
        &mut self,
        ui: &mut Ui,
        vscroll_rect: Rect,
        hscroll_rect: Rect,
        code_rect: Rect,
        max_scroll_y: f32,
        max_scroll_x: f32,
    ) {
        if max_scroll_y > 1.0 {
            let v_resp = ui.interact(
                vscroll_rect,
                self.id.with("vscroll"),
                Sense::click_and_drag(),
            );
            let total = max_scroll_y + code_rect.height();
            let thumb_h = ((code_rect.height() / total) * vscroll_rect.height())
                .clamp(24.0, vscroll_rect.height());
            let frac = (self.state.scroll_y / max_scroll_y).clamp(0.0, 1.0);
            let thumb_y = vscroll_rect.min.y + frac * (vscroll_rect.height() - thumb_h);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(vscroll_rect.min.x + 2.0, thumb_y),
                vec2(vscroll_rect.width() - 4.0, thumb_h),
            );
            let col = if v_resp.hovered() || v_resp.dragged() {
                self.theme.scrollbar_hover_bg
            } else {
                self.theme.scrollbar_bg
            };
            ui.painter()
                .rect_filled(thumb_rect, CornerRadius::same(99), col);
            if (v_resp.dragged_by(PointerButton::Primary)
                || v_resp.clicked_by(PointerButton::Primary))
                && let Some(p) = ui.input(|i| i.pointer.interact_pos())
            {
                let f = ((p.y - vscroll_rect.min.y - thumb_h * 0.5)
                    / (vscroll_rect.height() - thumb_h).max(1.0))
                .clamp(0.0, 1.0);
                let target = f * max_scroll_y;
                if v_resp.dragged() || !self.state.smooth_animations {
                    self.state.scroll_y_spring.snap_to(target);
                    self.state.scroll_y = target;
                } else {
                    self.state.scroll_y_spring.set_target(target);
                }
            }
        }

        if max_scroll_x > 1.0 {
            let h_resp = ui.interact(
                hscroll_rect,
                self.id.with("hscroll"),
                Sense::click_and_drag(),
            );
            let total = max_scroll_x + code_rect.width();
            let thumb_w = ((code_rect.width() / total) * hscroll_rect.width())
                .clamp(24.0, hscroll_rect.width());
            let frac = (self.state.scroll_x / max_scroll_x).clamp(0.0, 1.0);
            let thumb_x = hscroll_rect.min.x + frac * (hscroll_rect.width() - thumb_w);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(thumb_x, hscroll_rect.min.y + 2.0),
                vec2(thumb_w, hscroll_rect.height() - 4.0),
            );
            let col = if h_resp.hovered() || h_resp.dragged() {
                self.theme.scrollbar_hover_bg
            } else {
                self.theme.scrollbar_bg
            };
            ui.painter()
                .rect_filled(thumb_rect, CornerRadius::same(99), col);
            if (h_resp.dragged_by(PointerButton::Primary)
                || h_resp.clicked_by(PointerButton::Primary))
                && let Some(p) = ui.input(|i| i.pointer.interact_pos())
            {
                let f = ((p.x - hscroll_rect.min.x - thumb_w * 0.5)
                    / (hscroll_rect.width() - thumb_w).max(1.0))
                .clamp(0.0, 1.0);
                let target = f * max_scroll_x;
                if h_resp.dragged() || !self.state.smooth_animations {
                    self.state.scroll_x_spring.snap_to(target);
                    self.state.scroll_x = target;
                } else {
                    self.state.scroll_x_spring.set_target(target);
                }
            }
        }
    }

    fn paint_find_widget(
        &mut self,
        ui: &mut Ui,
        top_right: Pos2,
        matches: &[(Position, Position)],
        code_rect: Rect,
        row_h: f32,
    ) -> bool {
        // Handle Escape even when Find/Replace input box holds focus!
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.state.find.open = false;
            self.state.request_editor_focus = true;
            return false;
        }

        let t = if self.state.smooth_animations {
            ease_out_cubic(self.state.find.opened_at.elapsed().as_secs_f32() / 0.16)
        } else {
            1.0
        };
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        let y_slide = (1.0 - t) * -10.0;

        let mut modified = false;
        let width = 392.0;
        let height = if self.state.find.replace_open {
            68.0
        } else {
            36.0
        };
        let widget_rect = Rect::from_min_size(
            Pos2::new(
                (top_right.x - width).max(code_rect.min.x + 8.0),
                top_right.y + y_slide,
            ),
            vec2(width.min(code_rect.width() - 16.0), height),
        );

        let editor_id = self.id;
        egui::Area::new(self.id.with("find_widget"))
            .order(egui::Order::Foreground)
            .fixed_pos(widget_rect.min)
            .show(ui.ctx(), |ui| {
                let outer_r = CornerRadius::same(10);
                egui::Frame::new()
                    .fill(self.theme.glass_popup_bg)
                    .stroke(Stroke::new(1.0, self.theme.glass_rim))
                    .corner_radius(outer_r)
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(110),
                    })
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(widget_rect.width() - 16.0);
                        ui.horizontal(|ui| {
                            let toggle_icon = if self.state.find.replace_open {
                                codicon::CHEVRON_DOWN
                            } else {
                                codicon::CHEVRON_RIGHT
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(toggle_icon)
                                            .font(FontId::new(
                                                14.0,
                                                FontFamily::Name(FONT_CODICON.into()),
                                            ))
                                            .color(self.theme.side_bar_fg),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.state.find.replace_open = !self.state.find.replace_open;
                            }

                            let input_id = self.id.with("find_query");
                            let resp = ui.add_sized(
                                vec2(150.0, 24.0),
                                egui::TextEdit::singleline(&mut self.state.find.query)
                                    .id(input_id)
                                    .hint_text("Find"),
                            );
                            if self.state.find.focus_input {
                                resp.request_focus();
                                self.state.find.focus_input = false;
                            }
                            if ((resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                                || ui.input(|i| i.key_pressed(Key::F3)))
                                && !matches.is_empty()
                            {
                                if ui.input(|i| i.modifiers.shift) {
                                    self.state.find.current_match_idx = self
                                        .state
                                        .find
                                        .current_match_idx
                                        .checked_sub(1)
                                        .unwrap_or(matches.len() - 1);
                                } else {
                                    self.state.find.current_match_idx =
                                        (self.state.find.current_match_idx + 1) % matches.len();
                                }
                                let (ms, me) = matches[self.state.find.current_match_idx];
                                self.buffer.set_single_cursor(Selection::new(ms, me));
                                self.state
                                    .scroll_to_line(ms.line, row_h, code_rect.height());
                            }

                            toggle_chip(
                                ui,
                                self.theme,
                                &mut self.state.find.case_sensitive,
                                codicon::CASE_SENSITIVE,
                                "Match Case",
                            );
                            toggle_chip(
                                ui,
                                self.theme,
                                &mut self.state.find.whole_word,
                                codicon::WHOLE_WORD,
                                "Match Whole Word",
                            );
                            toggle_chip(
                                ui,
                                self.theme,
                                &mut self.state.find.use_regex,
                                codicon::REGEX,
                                "Use Regular Expression",
                            );

                            let count_txt = if self.state.find.query.is_empty()
                                || matches.is_empty()
                            {
                                "No results".to_string()
                            } else {
                                let idx = (self.state.find.current_match_idx % matches.len()) + 1;
                                format!("{idx} of {}", matches.len())
                            };
                            ui.label(egui::RichText::new(count_txt).size(11.5).color(
                                if matches.is_empty() && !self.state.find.query.is_empty() {
                                    self.theme.error_fg
                                } else {
                                    self.theme.muted_fg
                                },
                            ));

                            if codicon_icon_btn(ui, self.theme, codicon::ARROW_UP, "Previous Match")
                                && !matches.is_empty()
                            {
                                self.state.find.current_match_idx = self
                                    .state
                                    .find
                                    .current_match_idx
                                    .checked_sub(1)
                                    .unwrap_or(matches.len() - 1);
                                let (ms, me) = matches[self.state.find.current_match_idx];
                                self.buffer.set_single_cursor(Selection::new(ms, me));
                                self.state
                                    .scroll_to_line(ms.line, row_h, code_rect.height());
                            }
                            if codicon_icon_btn(ui, self.theme, codicon::ARROW_DOWN, "Next Match")
                                && !matches.is_empty()
                            {
                                self.state.find.current_match_idx =
                                    (self.state.find.current_match_idx + 1) % matches.len();
                                let (ms, me) = matches[self.state.find.current_match_idx];
                                self.buffer.set_single_cursor(Selection::new(ms, me));
                                self.state
                                    .scroll_to_line(ms.line, row_h, code_rect.height());
                            }
                            if codicon_icon_btn(ui, self.theme, codicon::CLOSE, "Close (Escape)") {
                                self.state.find.open = false;
                                ui.ctx().memory_mut(|m| m.request_focus(editor_id));
                            }
                        });

                        if self.state.find.replace_open {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                let rep_resp = ui.add_sized(
                                    vec2(150.0, 24.0),
                                    egui::TextEdit::singleline(&mut self.state.find.replacement)
                                        .hint_text("Replace"),
                                );
                                let enter_replace =
                                    rep_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                if (codicon_icon_btn(ui, self.theme, codicon::REPLACE, "Replace")
                                    || enter_replace)
                                    && !matches.is_empty()
                                {
                                    let idx = self.state.find.current_match_idx % matches.len();
                                    let (ms, me) = matches[idx];
                                    self.buffer
                                        .replace_range(ms, me, &self.state.find.replacement);
                                    modified = true;
                                }
                                if codicon_icon_btn(
                                    ui,
                                    self.theme,
                                    codicon::REPLACE_ALL,
                                    "Replace All",
                                ) && !self.state.find.query.is_empty()
                                {
                                    let count = self.buffer.replace_all(
                                        &self.state.find.query,
                                        &self.state.find.replacement,
                                        self.state.find.case_sensitive,
                                        self.state.find.whole_word,
                                        self.state.find.use_regex,
                                    );
                                    if count > 0 {
                                        modified = true;
                                    }
                                }
                            });
                        }
                    });
            });

        modified
    }

    fn paint_suggest_popup(&mut self, ui: &mut Ui, anchor: Pos2, code_rect: Rect) -> bool {
        let t = if self.state.smooth_animations {
            ease_out_cubic(self.state.suggest.opened_at.elapsed().as_secs_f32() / 0.14)
        } else {
            1.0
        };
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        let mut accepted = false;
        let max_items = self.state.suggest.items.len().min(8);
        let popup_w = 260.0;
        let popup_h = max_items as f32 * 24.0 + 10.0;
        let pos_y = if anchor.y + popup_h > code_rect.max.y {
            (anchor.y - popup_h - 20.0).max(code_rect.min.y)
        } else {
            anchor.y + (1.0 - t) * 5.0
        };
        let pos_x = anchor.x.clamp(
            code_rect.min.x,
            (code_rect.max.x - popup_w).max(code_rect.min.x),
        );

        egui::Area::new(self.id.with("suggest_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(pos_x, pos_y))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(self.theme.glass_popup_bg)
                    .stroke(Stroke::new(1.0, self.theme.glass_rim))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 20,
                        spread: 0,
                        color: Color32::from_black_alpha(120),
                    })
                    .inner_margin(egui::Margin::same(5))
                    .show(ui, |ui| {
                        ui.set_width(popup_w - 10.0);
                        let items = self.state.suggest.items.clone();
                        for (idx, (label, kind)) in items.iter().take(10).enumerate() {
                            let selected = idx == self.state.suggest.selected;
                            let (row_rect, resp) =
                                ui.allocate_exact_size(vec2(popup_w - 10.0, 22.0), Sense::click());
                            if selected {
                                paint_liquid_glass_panel(
                                    ui.painter(),
                                    row_rect,
                                    CornerRadius::same(6),
                                    self.theme.list_active_sel_bg,
                                    self.theme,
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::same(6),
                                    self.theme.list_hover_bg,
                                );
                            }

                            let (icon, icon_col) = match kind {
                                SuggestKind::Keyword => {
                                    (codicon::SYMBOL_KEYWORD, self.theme.syn_keyword)
                                }
                                SuggestKind::Function => {
                                    (codicon::SYMBOL_FUNCTION, self.theme.syn_function)
                                }
                                SuggestKind::Type => (codicon::SYMBOL_CLASS, self.theme.syn_type),
                                SuggestKind::Word => {
                                    (codicon::SYMBOL_VARIABLE, self.theme.syn_variable)
                                }
                            };
                            ui.painter().text(
                                Pos2::new(row_rect.min.x + 8.0, row_rect.center().y),
                                Align2::LEFT_CENTER,
                                icon.to_string(),
                                FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
                                icon_col,
                            );
                            ui.painter().with_clip_rect(row_rect).text(
                                Pos2::new(row_rect.min.x + 28.0, row_rect.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::new(12.5, FontFamily::Monospace),
                                if selected {
                                    self.theme.list_active_sel_fg
                                } else {
                                    self.theme.side_bar_fg
                                },
                            );

                            if resp.clicked() {
                                self.state.suggest.selected = idx;
                                self.accept_suggestion();
                                accepted = true;
                            }
                        }
                    });
            });

        accepted
    }
}

fn toggle_chip(ui: &mut Ui, theme: &VsTheme, state: &mut bool, glyph: char, tooltip: &str) {
    let bg = if *state {
        theme.input_option_active_bg
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if *state {
        Stroke::new(1.0, theme.input_option_active_border)
    } else {
        Stroke::NONE
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    if *state || resp.hovered() {
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            if *state { bg } else { theme.list_hover_bg },
            stroke,
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
        if *state {
            theme.tab_active_fg
        } else {
            theme.muted_fg
        },
    );
    if resp.on_hover_text(tooltip).clicked() {
        *state = !*state;
    }
}

fn codicon_icon_btn(ui: &mut Ui, theme: &VsTheme, glyph: char, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme.list_hover_bg);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(13.5, FontFamily::Name(FONT_CODICON.into())),
        theme.side_bar_fg,
    );
    resp.on_hover_text(tooltip).clicked()
}

pub fn char_col_to_galley_col(line: &str, col: usize, tab_size: usize) -> usize {
    let tab = tab_size.max(1);
    let mut vis = 0usize;
    for ch in line.chars().take(col) {
        if ch == '\t' {
            vis += tab - (vis % tab);
        } else {
            vis += 1;
        }
    }
    vis
}

pub fn galley_col_to_char_col(line: &str, target_galley_col: usize, tab_size: usize) -> usize {
    let tab = tab_size.max(1);
    let mut vis = 0usize;
    for (col, ch) in line.chars().enumerate() {
        if vis >= target_galley_col {
            return col;
        }
        let step = if ch == '\t' { tab - (vis % tab) } else { 1 };
        if vis + step > target_galley_col {
            return if target_galley_col - vis < vis + step - target_galley_col {
                col
            } else {
                col + 1
            };
        }
        vis += step;
    }
    line.chars().count()
}

pub fn visual_col_to_char_col(line: &str, target_vis: f32, tab_size: usize) -> usize {
    let tab = tab_size.max(1);
    let mut vis = 0usize;
    let mut col = 0usize;
    for ch in line.chars() {
        let step = if ch == '\t' { tab - (vis % tab) } else { 1 };
        if (vis as f32 + step as f32 * 0.5) >= target_vis {
            break;
        }
        vis += step;
        col += 1;
    }
    col
}

fn exact_line_local_x(
    galley: Option<&Galley>,
    line: &str,
    col: usize,
    tab_size: usize,
    char_w: f32,
) -> f32 {
    if line.is_empty() || col == 0 {
        return 0.0;
    }
    let g_col = char_col_to_galley_col(line, col, tab_size);
    if let Some(g) = galley {
        let max_c = g.text().chars().count();
        g.pos_from_cursor(CCursor::new(g_col.min(max_c))).min.x
    } else {
        g_col as f32 * char_w
    }
}

fn code_x(
    galley: Option<&Galley>,
    line: &str,
    col: usize,
    tab_size: usize,
    char_w: f32,
    code_rect: Rect,
    scroll_x: f32,
) -> f32 {
    code_rect.min.x + 8.0 + exact_line_local_x(galley, line, col, tab_size, char_w) - scroll_x
}

fn calc_max_scroll_y(line_count: usize, row_h: f32, view_h: f32) -> f32 {
    let content_h = line_count as f32 * row_h;
    let bottom_pad = if content_h > view_h * 0.85 {
        row_h * 4.0
    } else {
        0.0
    };
    (content_h + bottom_pad - view_h).max(0.0)
}

#[allow(clippy::too_many_arguments)]
fn screen_to_buffer_pos(
    pos: Pos2,
    code_rect: Rect,
    scroll_x: f32,
    scroll_y: f32,
    char_w: f32,
    row_h: f32,
    tab_size: usize,
    buffer: &TextBuffer,
    galley_cache: &HashMap<usize, Arc<Galley>>,
) -> Position {
    let rel_y = (pos.y - code_rect.min.y + scroll_y).max(0.0);
    let line = ((rel_y / row_h).floor() as usize).min(buffer.line_count().saturating_sub(1));
    let rel_x = (pos.x - (code_rect.min.x + 8.0) + scroll_x).max(0.0);
    let line_text = buffer.line_text(line);
    let line_len = buffer.line_len(line);
    let col = if let Some(g) = galley_cache.get(&line) {
        let ccursor = g.cursor_from_pos(vec2(rel_x, g.size().y * 0.5));
        galley_col_to_char_col(&line_text, ccursor.index.into(), tab_size).min(line_len)
    } else {
        let vis_col = rel_x / char_w;
        visual_col_to_char_col(&line_text, vis_col, tab_size).min(line_len)
    };
    Position::new(line, col)
}

fn build_line_layout_job(
    line: &str,
    spans: &[crate::syntax::StyledSpan],
    font_id: FontId,
    default_color: Color32,
    tab_size: usize,
    render_whitespace: bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.wrap.break_anywhere = false;
    let tab = tab_size.max(1);
    let mut vis_col = 0usize;

    let append_chunk =
        |job: &mut LayoutJob, chunk: &str, color: Color32, italic: bool, vis_col: &mut usize| {
            let mut expanded = String::with_capacity(chunk.len());
            for ch in chunk.chars() {
                if ch == '\t' {
                    let spaces = tab - (*vis_col % tab);
                    if render_whitespace {
                        expanded.push('→');
                        for _ in 1..spaces {
                            expanded.push(' ');
                        }
                    } else {
                        for _ in 0..spaces {
                            expanded.push(' ');
                        }
                    }
                    *vis_col += spaces;
                } else if ch == ' ' && render_whitespace {
                    expanded.push('·');
                    *vis_col += 1;
                } else {
                    expanded.push(ch);
                    *vis_col += 1;
                }
            }
            job.append(
                &expanded,
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color,
                    italics: false,
                    ..Default::default()
                },
            );
            let _ = italic;
        };

    if spans.is_empty() {
        append_chunk(&mut job, line, default_color, false, &mut vis_col);
        return job;
    }

    let mut byte_cursor = 0usize;
    for span in spans {
        let s = span.start_byte.min(line.len());
        let e = span.end_byte.min(line.len());
        if s > byte_cursor && line.is_char_boundary(byte_cursor) && line.is_char_boundary(s) {
            append_chunk(
                &mut job,
                &line[byte_cursor..s],
                default_color,
                false,
                &mut vis_col,
            );
            byte_cursor = s;
        }
        if e > byte_cursor && line.is_char_boundary(byte_cursor) && line.is_char_boundary(e) {
            append_chunk(
                &mut job,
                &line[byte_cursor..e],
                span.color,
                span.italic,
                &mut vis_col,
            );
            byte_cursor = e;
        }
    }
    if byte_cursor < line.len() && line.is_char_boundary(byte_cursor) {
        append_chunk(
            &mut job,
            &line[byte_cursor..],
            default_color,
            false,
            &mut vis_col,
        );
    }
    job
}

fn paint_squiggle(painter: &egui::Painter, x0: f32, x1: f32, y: f32, color: Color32) {
    let mut pts = Vec::new();
    let step = 3.0;
    let mut x = x0;
    let mut up = true;
    while x < x1 {
        pts.push(Pos2::new(x, if up { y - 1.4 } else { y + 1.0 }));
        x += step;
        up = !up;
    }
    pts.push(Pos2::new(x1, if up { y - 1.4 } else { y + 1.0 }));
    if pts.len() >= 2 {
        painter.line(pts, Stroke::new(1.15, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn galley_tab_column_roundtrip_and_scroll_bounds() {
        let line = "\t  fn test()";
        assert_eq!(char_col_to_galley_col(line, 0, 4), 0);
        assert_eq!(char_col_to_galley_col(line, 1, 4), 4);
        assert_eq!(char_col_to_galley_col(line, 3, 4), 6);
        assert_eq!(galley_col_to_char_col(line, 4, 4), 1);
        assert_eq!(galley_col_to_char_col(line, 6, 4), 3);

        // Short file below 85% viewport height never gets artificial scroll padding
        assert_eq!(calc_max_scroll_y(10, 22.0, 600.0), 0.0);
        // Full page gets exactly 4 rows bottom margin instead of huge blank void
        let max_full = calc_max_scroll_y(40, 22.0, 600.0);
        assert!((max_full - (40.0 * 22.0 + 4.0 * 22.0 - 600.0)).abs() < 0.01);
    }

    #[test]
    fn spacebar_and_shift_enter_do_not_teleport_or_eat_brackets() {
        let ctx = egui::Context::default();
        let theme = VsTheme::from_kind(VsThemeKind::LiquidGlassDark);
        let syntax = SyntaxEngine::new();
        let mut buffer =
            TextBuffer::from_str_with_title("test.cpp", "line zero\nline one\nint main() ");
        buffer.set_single_cursor(Selection::caret(Position::new(2, 11)));
        let mut state = EditorState {
            request_editor_focus: true,
            ..Default::default()
        };
        let ed_id = Id::unique("test_ed");

        // Frame 0: render widget so it exists in prev_pass hit-testing
        let raw0 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut out0 = ctx.run_ui(raw0, |ui| {
            let w = EditorWidget {
                id: ed_id,
                buffer: &mut buffer,
                state: &mut state,
                theme: &theme,
                syntax: &syntax,
                diagnostics: &[],
                is_focused_group: true,
                workspace_words: &[],
                modal_open: false,
            };
            w.show(ui);
        });
        out0.textures_delta.clear();

        // Frame 1: click line 0 so pointer.interact_pos() is parked on line 0
        let mut raw1 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        raw1.events.push(Event::PointerMoved(Pos2::new(60.0, 8.0)));
        raw1.events.push(Event::PointerButton {
            pos: Pos2::new(60.0, 8.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        raw1.events.push(Event::PointerButton {
            pos: Pos2::new(60.0, 8.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        let mut out1 = ctx.run_ui(raw1, |ui| {
            let w = EditorWidget {
                id: ed_id,
                buffer: &mut buffer,
                state: &mut state,
                theme: &theme,
                syntax: &syntax,
                diagnostics: &[],
                is_focused_group: true,
                workspace_words: &[],
                modal_open: false,
            };
            w.show(ui);
        });
        out1.textures_delta.clear();
        // Move caret back down to end of line 2 (without moving mouse!)
        buffer.set_single_cursor(Selection::caret(Position::new(2, 11)));

        // Frame 2: press Spacebar while pointer.interact_pos() is on line 0 — cursor MUST stay on line 2!
        let mut raw2 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        raw2.events.push(Event::Text(" ".to_string()));
        raw2.events.push(Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut out2 = ctx.run_ui(raw2, |ui| {
            let w = EditorWidget {
                id: ed_id,
                buffer: &mut buffer,
                state: &mut state,
                theme: &theme,
                syntax: &syntax,
                diagnostics: &[],
                is_focused_group: true,
                workspace_words: &[],
                modal_open: false,
            };
            w.show(ui);
        });
        out2.textures_delta.clear();
        assert_eq!(buffer.primary_cursor().head.line, 2);
        assert_eq!(buffer.line_text(2), "int main()  ");

        // Frame 3: type `{` then press Shift+Enter — closing `}` MUST survive cleanly!
        let mut raw3 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        raw3.events.push(Event::Text("{".to_string()));
        raw3.events.push(Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        });
        let mut out3 = ctx.run_ui(raw3, |ui| {
            let w = EditorWidget {
                id: ed_id,
                buffer: &mut buffer,
                state: &mut state,
                theme: &theme,
                syntax: &syntax,
                diagnostics: &[],
                is_focused_group: true,
                workspace_words: &[],
                modal_open: false,
            };
            w.show(ui);
        });
        out3.textures_delta.clear();
        assert_eq!(buffer.line_text(2), "int main()  {");
        assert_eq!(buffer.line_text(3), "    ");
        assert_eq!(buffer.line_text(4), "}");
        assert_eq!(buffer.primary_cursor().head, Position::new(3, 4));
    }

    #[test]
    fn no_vertical_indent_guides_shown_by_default() {
        let ctx = egui::Context::default();
        let theme = VsTheme::from_kind(VsThemeKind::LiquidGlassDark);
        let syntax = SyntaxEngine::new();
        let mut buffer = TextBuffer::from_str_with_title(
            "cow.cpp",
            "#include <iostream>\nint main() {\n    int num1, num2;\n\n    cout << num1;\n        int nested = 1;\n    return 0;\n}",
        );
        let mut state = EditorState::default();
        assert!(!state.show_indent_guides);

        let count_guide_strokes = |shapes: &[egui::epaint::ClippedShape]| -> usize {
            shapes
                .iter()
                .filter(|cs| {
                    matches!(
                        &cs.shape,
                        egui::Shape::LineSegment { stroke, .. }
                            if stroke.color == theme.editor_indent_guide
                    )
                })
                .count()
        };

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let w = EditorWidget {
                id: Id::unique("test_no_guides"),
                buffer: &mut buffer,
                state: &mut state,
                theme: &theme,
                syntax: &syntax,
                diagnostics: &[],
                is_focused_group: true,
                workspace_words: &[],
                modal_open: false,
            };
            w.show(ui);
        });
        out.textures_delta.clear();
        assert_eq!(
            count_guide_strokes(&out.shapes),
            0,
            "indent guide vertical line should not be painted by default"
        );

        // Even when opted in, 4-space lines draw 0 lines against text; only 8-space line draws 1 guide strictly inside indent
        state.show_indent_guides = true;
        let raw_on = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut out_on = ctx.run_ui(raw_on, |ui| {
            let w = EditorWidget {
                id: Id::unique("test_no_guides"),
                buffer: &mut buffer,
                state: &mut state,
                theme: &theme,
                syntax: &syntax,
                diagnostics: &[],
                is_focused_group: true,
                workspace_words: &[],
                modal_open: false,
            };
            w.show(ui);
        });
        out_on.textures_delta.clear();
        assert_eq!(count_guide_strokes(&out_on.shapes), 1);
    }
}
