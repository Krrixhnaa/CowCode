use crate::editor::{TextBuffer, is_word_char};
use crate::icons::{FONT_CODICON, codicon, file_icon};
use crate::theme::{VsTheme, paint_tactile_icon_bg, tactile_button_state, tactile_pill_button};
use crate::workbench::git::GitFileStatus;
use egui::{
    Align2, CornerRadius, FontFamily, FontId, Key, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    Ui, vec2,
};
use ignore::WalkBuilder;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Clone, Debug)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub expanded: bool,
    pub children_loaded: bool,
    pub children: Vec<TreeEntry>,
}

impl TreeEntry {
    pub fn from_dir(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Workspace")
            .to_string();
        let mut node = Self {
            path,
            name,
            is_dir: true,
            expanded: true,
            children_loaded: false,
            children: Vec::new(),
        };
        node.load_children();
        node
    }

    pub fn load_children(&mut self) {
        if !self.is_dir {
            return;
        }
        let prev_expanded: HashSet<PathBuf> = collect_expanded(&self.children);
        self.children.clear();
        self.children_loaded = true;

        let Ok(read_dir) = fs::read_dir(&self.path) else {
            return;
        };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in read_dir.flatten() {
            if dirs.len() + files.len() >= 3_000 {
                break;
            }
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = p.is_dir();
            if is_dir {
                let was_exp = prev_expanded.contains(&p);
                let mut child = Self {
                    path: p,
                    name,
                    is_dir: true,
                    expanded: was_exp,
                    children_loaded: false,
                    children: Vec::new(),
                };
                if was_exp {
                    child.load_children();
                }
                dirs.push(child);
            } else {
                files.push(Self {
                    path: p,
                    name,
                    is_dir: false,
                    expanded: false,
                    children_loaded: true,
                    children: Vec::new(),
                });
            }
        }
        dirs.sort_by_key(|d| d.name.to_ascii_lowercase());
        files.sort_by_key(|f| f.name.to_ascii_lowercase());
        self.children.extend(dirs);
        self.children.extend(files);
    }

    pub fn collapse_all(&mut self) {
        for child in &mut self.children {
            if child.is_dir {
                child.expanded = false;
                child.collapse_all();
            }
        }
    }

    pub fn expand_path(&mut self, target: &Path) -> bool {
        if self.path == target {
            if self.is_dir {
                self.expanded = true;
                if !self.children_loaded {
                    self.load_children();
                }
            }
            return true;
        }
        if target.starts_with(&self.path) {
            self.expanded = true;
            if !self.children_loaded {
                self.load_children();
            }
            for child in &mut self.children {
                if child.is_dir && child.expand_path(target) {
                    return true;
                }
            }
        }
        false
    }

    pub fn find_mut(&mut self, path: &Path) -> Option<&mut TreeEntry> {
        if self.path == path {
            return Some(self);
        }
        for c in &mut self.children {
            if let Some(found) = c.find_mut(path) {
                return Some(found);
            }
        }
        None
    }
}

fn collect_expanded(entries: &[TreeEntry]) -> HashSet<PathBuf> {
    let mut set = HashSet::new();
    for e in entries {
        if e.is_dir && e.expanded {
            set.insert(e.path.clone());
            set.extend(collect_expanded(&e.children));
        }
    }
    set
}

#[derive(Clone, Debug)]
pub enum InlineInputMode {
    NewFile { parent: PathBuf },
    NewFolder { parent: PathBuf },
    Rename { target: PathBuf },
}

#[derive(Clone, Debug)]
pub enum ExplorerAction {
    None,
    OpenFolderDialog,
    OpenFile(PathBuf),
    SelectOpenTab(usize),
    CloseOpenTab(usize),
    Refresh,
    FileCreated(PathBuf),
    FileRenamed { old: PathBuf, new: PathBuf },
    FileDeleted(PathBuf),
}

pub struct OpenEditorRef {
    pub tab_index: usize,
    pub title: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub is_active: bool,
}

#[derive(Clone)]
enum FlatRow {
    Entry {
        path: PathBuf,
        name: String,
        is_dir: bool,
        expanded: bool,
        depth: usize,
    },
    InlineCreate {
        depth: usize,
    },
}

pub struct ExplorerState {
    pub root: Option<TreeEntry>,
    pub selected_path: Option<PathBuf>,
    pub open_editors_expanded: bool,
    pub workspace_expanded: bool,
    pub inline_input: Option<(InlineInputMode, String, u8)>, // mode, text, skip_blur_frames
    pub all_files_index: Vec<PathBuf>,
    pub workspace_words: Vec<String>,
    index_rx: Option<Receiver<(Vec<PathBuf>, Vec<String>)>>,
}

impl Default for ExplorerState {
    fn default() -> Self {
        Self {
            root: None,
            selected_path: None,
            open_editors_expanded: true,
            workspace_expanded: true,
            inline_input: None,
            all_files_index: Vec::new(),
            workspace_words: Vec::new(),
            index_rx: None,
        }
    }
}

impl ExplorerState {
    pub fn trim_memory(&mut self) {
        self.all_files_index.shrink_to_fit();
        self.workspace_words.shrink_to_fit();
    }

    pub fn set_root(&mut self, dir: PathBuf, ctx: egui::Context) {
        self.root = Some(TreeEntry::from_dir(dir.clone()));
        self.selected_path = Some(dir.clone());
        self.spawn_index_worker(dir, ctx);
    }

    pub fn refresh(&mut self, ctx: egui::Context) {
        if let Some(root) = &mut self.root {
            let root_path = root.path.clone();
            root.load_children();
            self.spawn_index_worker(root_path, ctx);
        }
    }

    pub fn poll_index(&mut self) -> bool {
        if let Some(rx) = &self.index_rx
            && let Ok((files, words)) = rx.try_recv()
        {
            self.all_files_index = files;
            self.workspace_words = words;
            self.index_rx = None;
            return true;
        }
        false
    }

    fn spawn_index_worker(&mut self, dir: PathBuf, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.index_rx = Some(rx);

        thread::spawn(move || {
            let mut files = Vec::new();
            let walker = WalkBuilder::new(&dir)
                .hidden(false)
                .filter_entry(|e| {
                    let n = e.file_name().to_string_lossy();
                    n != ".git"
                        && n != "target"
                        && n != "node_modules"
                        && n != "toolchain"
                        && n != ".cowcode_cpp_bin"
                })
                .build();
            for dent in walker.flatten() {
                if dent.file_type().is_some_and(|ft| ft.is_file()) {
                    files.push(dent.into_path());
                    if files.len() >= 4_000 {
                        break;
                    }
                }
            }
            files.sort();
            files.shrink_to_fit();

            let mut word_set = BTreeSet::new();
            let mut code_checked = 0usize;
            for p in &files {
                if code_checked >= 25 || word_set.len() >= 260 {
                    break;
                }
                let is_code = p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "rs" | "cpp" | "cc" | "c" | "h" | "hpp" | "py" | "ts" | "js"
                    )
                });
                if !is_code {
                    continue;
                }
                if let Ok(meta) = fs::metadata(p)
                    && meta.len() <= 256 * 1024
                    && let Ok(txt) = fs::read_to_string(p)
                {
                    code_checked += 1;
                    let mut cur = String::new();
                    for ch in txt.chars() {
                        if is_word_char(ch) {
                            cur.push(ch);
                        } else {
                            if cur.len() >= 3
                                && cur.len() <= 40
                                && !cur.chars().next().is_some_and(|c| c.is_ascii_digit())
                            {
                                word_set.insert(cur.clone());
                                if word_set.len() >= 260 {
                                    break;
                                }
                            }
                            cur.clear();
                        }
                    }
                    let _ = TextBuffer::new_untitled;
                }
            }

            let words: Vec<String> = word_set.into_iter().collect();
            let _ = tx.send((files, words));
            ctx.request_repaint();
        });
    }

    pub fn active_create_dir(&self) -> Option<PathBuf> {
        if let Some(sel) = &self.selected_path {
            if sel.is_dir() {
                return Some(sel.clone());
            }
            if let Some(parent) = sel.parent() {
                return Some(parent.to_path_buf());
            }
        }
        self.root.as_ref().map(|r| r.path.clone())
    }

    pub fn start_new_file(&mut self) {
        if let Some(parent) = self.active_create_dir() {
            if let Some(root) = &mut self.root {
                root.expand_path(&parent);
            }
            self.workspace_expanded = true;
            self.inline_input = Some((InlineInputMode::NewFile { parent }, String::new(), 5));
        }
    }

    pub fn start_new_folder(&mut self) {
        if let Some(parent) = self.active_create_dir() {
            if let Some(root) = &mut self.root {
                root.expand_path(&parent);
            }
            self.workspace_expanded = true;
            self.inline_input = Some((InlineInputMode::NewFolder { parent }, String::new(), 5));
        }
    }

    pub fn start_rename_selected(&mut self) {
        if let Some(sel) = &self.selected_path
            && self.root.as_ref().is_some_and(|r| &r.path != sel)
        {
            let name = sel
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            self.inline_input = Some((
                InlineInputMode::Rename {
                    target: sel.clone(),
                },
                name,
                5,
            ));
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &VsTheme,
        open_editors: &[OpenEditorRef],
        git_statuses: &BTreeMap<PathBuf, GitFileStatus>,
        active_file: Option<&Path>,
    ) -> ExplorerAction {
        let mut action = ExplorerAction::None;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("EXPLORER")
                    .size(11.0)
                    .color(theme.side_bar_title_fg),
            );
        });
        ui.add_space(4.0);

        // OPEN EDITORS collapsible section
        let _ = section_header(
            ui,
            theme,
            &mut self.open_editors_expanded,
            "OPEN EDITORS",
            false,
            |_| {},
        );
        if self.open_editors_expanded {
            for ed in open_editors {
                let row_h = 23.0;
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                let close_rect = Rect::from_min_size(
                    Pos2::new(rect.min.x + 8.0, rect.min.y + 3.0),
                    vec2(17.0, 17.0),
                );
                let row_main =
                    Rect::from_min_max(Pos2::new(close_rect.max.x + 2.0, rect.min.y), rect.max);

                let close_resp = ui.interact(
                    close_rect,
                    ui.unique_id().with(("oe_close", ed.tab_index)),
                    Sense::click(),
                );
                let row_resp = ui.interact(
                    row_main,
                    ui.unique_id().with(("oe_row", ed.tab_index)),
                    Sense::click(),
                );

                let row_hovered = row_resp.hovered() || close_resp.hovered();
                if ed.is_active {
                    ui.painter().rect_filled(
                        rect.shrink2(vec2(4.0, 1.0)),
                        CornerRadius::same(6),
                        theme.list_active_sel_bg,
                    );
                } else if row_hovered {
                    ui.painter().rect_filled(
                        rect.shrink2(vec2(4.0, 1.0)),
                        CornerRadius::same(6),
                        theme.list_hover_bg,
                    );
                }

                if ed.dirty && !close_resp.hovered() {
                    ui.painter().text(
                        close_rect.center(),
                        Align2::CENTER_CENTER,
                        codicon::CIRCLE_FILLED.to_string(),
                        FontId::new(10.0, FontFamily::Name(FONT_CODICON.into())),
                        theme.tab_active_fg,
                    );
                } else if row_hovered || ed.is_active {
                    if close_resp.hovered() {
                        ui.painter().rect_filled(
                            close_rect,
                            CornerRadius::same(4),
                            theme.list_hover_bg,
                        );
                    }
                    ui.painter().text(
                        close_rect.center(),
                        Align2::CENTER_CENTER,
                        codicon::CLOSE.to_string(),
                        FontId::new(12.0, FontFamily::Name(FONT_CODICON.into())),
                        theme.muted_fg,
                    );
                }

                let icon = ed
                    .path
                    .as_deref()
                    .map(|p| file_icon(p, theme.is_light))
                    .unwrap_or(crate::icons::FileIcon {
                        glyph: codicon::FILE,
                        font: FONT_CODICON,
                        color: theme.muted_fg,
                    });
                ui.painter().text(
                    Pos2::new(rect.min.x + 30.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    icon.glyph.to_string(),
                    FontId::new(14.0, FontFamily::Name(icon.font.into())),
                    icon.color,
                );
                let open_clip = Rect::from_min_max(
                    Pos2::new(rect.min.x + 48.0, rect.min.y),
                    Pos2::new((rect.max.x - 28.0).max(rect.min.x + 56.0), rect.max.y),
                );
                ui.painter().with_clip_rect(open_clip).text(
                    Pos2::new(rect.min.x + 48.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &ed.title,
                    FontId::new(13.0, FontFamily::Proportional),
                    if ed.is_active {
                        theme.list_active_sel_fg
                    } else {
                        theme.side_bar_fg
                    },
                );

                if close_resp.clicked() {
                    action = ExplorerAction::CloseOpenTab(ed.tab_index);
                } else if row_resp.clicked() {
                    action = ExplorerAction::SelectOpenTab(ed.tab_index);
                }
            }
        }

        // Workspace Folder Section
        let Some(root_path) = self.root.as_ref().map(|r| r.path.clone()) else {
            ui.add_space(16.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("You have not yet opened a folder.")
                            .size(12.5)
                            .color(theme.side_bar_fg),
                    );
                    ui.add_space(10.0);
                    let w = ui.available_width().max(120.0);
                    if tactile_pill_button(
                        ui,
                        theme,
                        vec2(w, 30.0),
                        7,
                        true,
                        "Open Folder",
                        FontId::new(12.5, egui::FontFamily::Proportional),
                        false,
                        None,
                    )
                    .clicked()
                    {
                        action = ExplorerAction::OpenFolderDialog;
                    }
                });
            return action;
        };

        let root_title = root_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("WORKSPACE")
            .to_ascii_uppercase();

        let mut header_act = None;
        section_header(
            ui,
            theme,
            &mut self.workspace_expanded,
            &root_title,
            true,
            |ui| {
                if mini_header_btn(ui, theme, codicon::NEW_FILE, "New File...") {
                    header_act = Some(0);
                }
                if mini_header_btn(ui, theme, codicon::NEW_FOLDER, "New Folder...") {
                    header_act = Some(1);
                }
                if mini_header_btn(ui, theme, codicon::REFRESH, "Refresh Explorer") {
                    header_act = Some(2);
                }
                if mini_header_btn(
                    ui,
                    theme,
                    codicon::COLLAPSE_ALL,
                    "Collapse Folders in Explorer",
                ) {
                    header_act = Some(3);
                }
            },
        );

        match header_act {
            Some(0) => self.start_new_file(),
            Some(1) => self.start_new_folder(),
            Some(2) => action = ExplorerAction::Refresh,
            Some(3) => {
                if let Some(root) = &mut self.root {
                    root.collapse_all();
                }
            }
            _ => {}
        }

        // Keyboard shortcuts while tree pane hovered (F2 Rename / Delete)
        if ui.rect_contains_pointer(ui.available_rect_before_wrap()) && self.inline_input.is_none()
        {
            if ui.input(|i| i.key_pressed(Key::F2)) {
                self.start_rename_selected();
            } else if ui.input(|i| i.key_pressed(Key::Delete))
                && let Some(sel) = self.selected_path.clone()
                && sel != root_path
            {
                let ok = if sel.is_dir() {
                    fs::remove_dir_all(&sel).is_ok()
                } else {
                    fs::remove_file(&sel).is_ok()
                };
                if ok {
                    action = ExplorerAction::FileDeleted(sel);
                }
            }
        }

        if self.workspace_expanded {
            // Flatten visible tree rows cleanly so ScrollArea::show_rows only renders viewport rows!
            let mut flat = Vec::new();
            let inline_parent = self.inline_input.as_ref().and_then(|(m, _, _)| match m {
                InlineInputMode::NewFile { parent } | InlineInputMode::NewFolder { parent } => {
                    Some(parent.clone())
                }
                InlineInputMode::Rename { .. } => None,
            });
            if inline_parent.as_ref() == Some(&root_path) {
                flat.push(FlatRow::InlineCreate { depth: 1 });
            }
            if let Some(root) = &self.root {
                flatten_tree(&root.children, 1, inline_parent.as_deref(), &mut flat);
            }

            let row_h = 23.0;
            let mut toggle_dir: Option<PathBuf> = None;
            let mut start_inline: Option<(InlineInputMode, String)> = None;
            let mut clear_inline = false;
            let mut commit_inline: Option<(InlineInputMode, String)> = None;
            let mut delete_target: Option<(PathBuf, bool)> = None;

            let inline_edit = &mut self.inline_input;
            let selected_path = &mut self.selected_path;

            ScrollArea::vertical()
                .id_salt("explorer_tree_scroll")
                .auto_shrink([false, false])
                .show_rows(ui, row_h, flat.len(), |ui, range| {
                    for row in &flat[range] {
                        match row {
                            FlatRow::InlineCreate { depth } => {
                                if let Some((mode, text, skip_blur)) = inline_edit.as_mut() {
                                    let indent = 12.0 + *depth as f32 * 13.0;
                                    let (box_r, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), row_h),
                                        Sense::hover(),
                                    );
                                    let inner = Rect::from_min_max(
                                        Pos2::new(box_r.min.x + indent, box_r.min.y + 1.0),
                                        Pos2::new(box_r.max.x - 6.0, box_r.max.y - 1.0),
                                    );
                                    let mut child_ui =
                                        ui.new_child(egui::UiBuilder::new().max_rect(inner));
                                    let r = child_ui.add_sized(
                                        inner.size(),
                                        egui::TextEdit::singleline(text).hint_text("Name..."),
                                    );
                                    if *skip_blur > 0 {
                                        r.request_focus();
                                        *skip_blur -= 1;
                                    }
                                    let enter =
                                        r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                    let esc = ui.input(|i| i.key_pressed(Key::Escape));
                                    let any_down = ui.input(|i| i.pointer.any_down());
                                    if enter {
                                        commit_inline = Some((mode.clone(), text.clone()));
                                        clear_inline = true;
                                    } else if esc
                                        || (r.lost_focus() && *skip_blur == 0 && !any_down)
                                    {
                                        clear_inline = true;
                                    }
                                }
                            }
                            FlatRow::Entry {
                                path,
                                name,
                                is_dir,
                                expanded,
                                depth,
                            } => {
                                // Inline rename check
                                if let Some((InlineInputMode::Rename { target }, text, skip_blur)) =
                                    inline_edit.as_mut()
                                    && target == path
                                {
                                    let indent = 12.0 + *depth as f32 * 13.0;
                                    let (box_r, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), row_h),
                                        Sense::hover(),
                                    );
                                    let inner = Rect::from_min_max(
                                        Pos2::new(box_r.min.x + indent, box_r.min.y + 1.0),
                                        Pos2::new(box_r.max.x - 6.0, box_r.max.y - 1.0),
                                    );
                                    let mut child_ui =
                                        ui.new_child(egui::UiBuilder::new().max_rect(inner));
                                    let r = child_ui
                                        .add_sized(inner.size(), egui::TextEdit::singleline(text));
                                    if *skip_blur > 0 {
                                        r.request_focus();
                                        *skip_blur -= 1;
                                    }
                                    let enter =
                                        r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                    let esc = ui.input(|i| i.key_pressed(Key::Escape));
                                    let any_down = ui.input(|i| i.pointer.any_down());
                                    if enter {
                                        commit_inline = Some((
                                            InlineInputMode::Rename {
                                                target: target.clone(),
                                            },
                                            text.clone(),
                                        ));
                                        clear_inline = true;
                                    } else if esc
                                        || (r.lost_focus() && *skip_blur == 0 && !any_down)
                                    {
                                        clear_inline = true;
                                    }
                                    continue;
                                }

                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), row_h),
                                    Sense::click(),
                                );
                                let is_selected = selected_path.as_ref() == Some(path)
                                    || active_file == Some(path.as_path());

                                if is_selected {
                                    ui.painter().rect_filled(
                                        rect.shrink2(vec2(4.0, 1.0)),
                                        CornerRadius::same(6),
                                        theme.list_active_sel_bg,
                                    );
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect.shrink2(vec2(4.0, 1.0)),
                                        CornerRadius::same(6),
                                        theme.list_hover_bg,
                                    );
                                }

                                // Fixed vertical indent guides inside Explorer panel (using rect.min.x!)
                                for d in 1..*depth {
                                    let gx = rect.min.x + 12.0 + d as f32 * 12.0;
                                    ui.painter().vline(
                                        gx,
                                        rect.min.y..=rect.max.y,
                                        Stroke::new(
                                            1.0,
                                            theme.editor_indent_guide.gamma_multiply(0.55),
                                        ),
                                    );
                                }

                                let x_start = rect.min.x + 6.0 + *depth as f32 * 12.0;
                                if *is_dir {
                                    let chev = if *expanded {
                                        codicon::CHEVRON_DOWN
                                    } else {
                                        codicon::CHEVRON_RIGHT
                                    };
                                    ui.painter().text(
                                        Pos2::new(x_start, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        chev.to_string(),
                                        FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
                                        theme.muted_fg,
                                    );
                                    let folder_icon = if *expanded {
                                        codicon::FOLDER_OPENED
                                    } else {
                                        codicon::FOLDER
                                    };
                                    ui.painter().text(
                                        Pos2::new(x_start + 16.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        folder_icon.to_string(),
                                        FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())),
                                        theme.muted_fg,
                                    );
                                } else {
                                    let icon = file_icon(path, theme.is_light);
                                    ui.painter().text(
                                        Pos2::new(x_start + 15.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        icon.glyph.to_string(),
                                        FontId::new(14.5, FontFamily::Name(icon.font.into())),
                                        icon.color,
                                    );
                                }

                                let git_st = git_statuses.get(path).copied();
                                let text_col = if is_selected {
                                    theme.list_active_sel_fg
                                } else {
                                    match git_st {
                                        Some(GitFileStatus::Modified) => theme.git_modified,
                                        Some(GitFileStatus::Added) => theme.git_added,
                                        Some(GitFileStatus::Untracked) => theme.git_untracked,
                                        Some(GitFileStatus::Deleted) => theme.git_deleted,
                                        None => theme.side_bar_fg,
                                    }
                                };

                                let text_x = x_start + 34.0;
                                let text_right = (rect.max.x - 24.0).max(text_x + 20.0);
                                let text_clip = Rect::from_min_max(
                                    Pos2::new(text_x, rect.min.y),
                                    Pos2::new(text_right, rect.max.y),
                                );
                                let galley = ui.painter().layout_no_wrap(
                                    name.clone(),
                                    FontId::new(13.0, FontFamily::Proportional),
                                    text_col,
                                );
                                ui.painter().with_clip_rect(text_clip).galley(
                                    Pos2::new(text_x, rect.center().y - galley.size().y * 0.5),
                                    galley,
                                    text_col,
                                );

                                if let Some(st) = git_st {
                                    let (badge, bcol) = match st {
                                        GitFileStatus::Modified => ("M", theme.git_modified),
                                        GitFileStatus::Added => ("A", theme.git_added),
                                        GitFileStatus::Untracked => ("U", theme.git_untracked),
                                        GitFileStatus::Deleted => ("D", theme.git_deleted),
                                    };
                                    ui.painter().text(
                                        Pos2::new(rect.max.x - 12.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        badge,
                                        FontId::new(11.0, FontFamily::Proportional),
                                        bcol,
                                    );
                                }

                                if resp.clicked() {
                                    *selected_path = Some(path.clone());
                                    if *is_dir {
                                        toggle_dir = Some(path.clone());
                                    } else {
                                        action = ExplorerAction::OpenFile(path.clone());
                                    }
                                }

                                let entry_path = path.clone();
                                let entry_is_dir = *is_dir;
                                let entry_name = name.clone();
                                resp.context_menu(|ui| {
                                    let target_dir = if entry_is_dir {
                                        entry_path.clone()
                                    } else {
                                        entry_path.parent().unwrap_or(&entry_path).to_path_buf()
                                    };
                                    if ui.button("New File...").clicked() {
                                        start_inline = Some((
                                            InlineInputMode::NewFile {
                                                parent: target_dir.clone(),
                                            },
                                            String::new(),
                                        ));
                                        ui.close();
                                    }
                                    if ui.button("New Folder...").clicked() {
                                        start_inline = Some((
                                            InlineInputMode::NewFolder { parent: target_dir },
                                            String::new(),
                                        ));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Rename...                        F2").clicked() {
                                        start_inline = Some((
                                            InlineInputMode::Rename {
                                                target: entry_path.clone(),
                                            },
                                            entry_name.clone(),
                                        ));
                                        ui.close();
                                    }
                                    if ui.button("Delete                          Del").clicked() {
                                        delete_target = Some((entry_path.clone(), entry_is_dir));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Copy Path").clicked() {
                                        ui.ctx()
                                            .copy_text(entry_path.to_string_lossy().into_owned());
                                        ui.close();
                                    }
                                    #[cfg(windows)]
                                    if ui.button("Reveal in File Explorer").clicked() {
                                        let _ = std::process::Command::new("explorer.exe")
                                            .arg(format!("/select,{}", entry_path.display()))
                                            .spawn();
                                        ui.close();
                                    }
                                    #[cfg(not(windows))]
                                    if ui.button("Open Containing Folder").clicked() {
                                        let folder = if entry_is_dir {
                                            entry_path.as_path()
                                        } else {
                                            entry_path.parent().unwrap_or(entry_path.as_path())
                                        };
                                        let _ = std::process::Command::new("xdg-open")
                                            .arg(folder)
                                            .spawn();
                                        ui.close();
                                    }
                                });
                            }
                        }
                    }
                });

            if let Some(dir_path) = toggle_dir
                && let Some(root) = &mut self.root
                && let Some(node) = root.find_mut(&dir_path)
            {
                node.expanded = !node.expanded;
                if node.expanded && !node.children_loaded {
                    node.load_children();
                }
            }
            if let Some((mode, initial)) = start_inline {
                if let InlineInputMode::NewFile { parent } | InlineInputMode::NewFolder { parent } =
                    &mode
                    && let Some(root) = &mut self.root
                {
                    root.expand_path(parent);
                }
                self.inline_input = Some((mode, initial, 5));
            } else if clear_inline {
                self.inline_input = None;
            }
            if let Some((mode, raw_name)) = commit_inline {
                let trimmed = raw_name.trim();
                if !trimmed.is_empty() {
                    match mode {
                        InlineInputMode::NewFile { parent } => {
                            let target = parent.join(trimmed);
                            if let Some(p) = target.parent() {
                                let _ = fs::create_dir_all(p);
                            }
                            if !target.exists() && fs::write(&target, b"").is_ok() {
                                action = ExplorerAction::FileCreated(target);
                            }
                        }
                        InlineInputMode::NewFolder { parent } => {
                            let target = parent.join(trimmed);
                            if fs::create_dir_all(&target).is_ok() {
                                action = ExplorerAction::Refresh;
                            }
                        }
                        InlineInputMode::Rename { target } => {
                            if let Some(parent) = target.parent() {
                                let new_path = parent.join(trimmed);
                                if new_path != target && fs::rename(&target, &new_path).is_ok() {
                                    action = ExplorerAction::FileRenamed {
                                        old: target,
                                        new: new_path,
                                    };
                                }
                            }
                        }
                    }
                }
            }
            if let Some((del_path, is_dir)) = delete_target {
                let ok = if is_dir {
                    fs::remove_dir_all(&del_path).is_ok()
                } else {
                    fs::remove_file(&del_path).is_ok()
                };
                if ok {
                    action = ExplorerAction::FileDeleted(del_path);
                }
            }
        }

        action
    }
}

fn flatten_tree(
    children: &[TreeEntry],
    depth: usize,
    inline_parent: Option<&Path>,
    out: &mut Vec<FlatRow>,
) {
    for entry in children {
        out.push(FlatRow::Entry {
            path: entry.path.clone(),
            name: entry.name.clone(),
            is_dir: entry.is_dir,
            expanded: entry.expanded,
            depth,
        });
        if entry.is_dir && entry.expanded {
            if inline_parent == Some(entry.path.as_path()) {
                out.push(FlatRow::InlineCreate { depth: depth + 1 });
            }
            flatten_tree(&entry.children, depth + 1, inline_parent, out);
        }
    }
}

fn section_header(
    ui: &mut Ui,
    theme: &VsTheme,
    expanded: &mut bool,
    title: &str,
    show_actions: bool,
    actions_ui: impl FnOnce(&mut Ui),
) -> bool {
    let h = 23.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    ui.painter().hline(
        rect.min.x..=rect.max.x,
        rect.min.y,
        Stroke::new(1.0, theme.side_bar_border),
    );
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme.list_hover_bg);
    }

    let chev = if *expanded {
        codicon::CHEVRON_DOWN
    } else {
        codicon::CHEVRON_RIGHT
    };
    ui.painter().text(
        Pos2::new(rect.min.x + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        chev.to_string(),
        FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
        theme.side_bar_fg,
    );
    ui.painter().text(
        Pos2::new(rect.min.x + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(11.0, FontFamily::Proportional),
        theme.side_bar_title_fg,
    );

    if show_actions && (resp.hovered() || ui.rect_contains_pointer(rect)) {
        let act_rect = Rect::from_min_max(
            Pos2::new((rect.max.x - 96.0).max(rect.min.x + 90.0), rect.min.y + 1.0),
            Pos2::new(rect.max.x - 4.0, rect.max.y - 1.0),
        );
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(act_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        actions_ui(&mut child_ui);
    }

    if resp.clicked() {
        *expanded = !*expanded;
        return true;
    }
    false
}

fn mini_header_btn(ui: &mut Ui, theme: &VsTheme, glyph: char, tooltip: &str) -> bool {
    let (raw_rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let rect = paint_tactile_icon_bg(
        ui,
        theme,
        raw_rect,
        5,
        false,
        theme.list_hover_bg,
        hover_t,
        press_t,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(13.5, FontFamily::Name(FONT_CODICON.into())),
        theme.side_bar_fg,
    );
    resp.on_hover_text(tooltip).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_navigation_and_inline_create_dir_logic() {
        let base = std::env::temp_dir().join(format!("cowcode_exp_test_{}", std::process::id()));
        let sub = base.join("src");
        let _ = fs::create_dir_all(&sub);
        let file = sub.join("main.rs");
        let _ = fs::write(&file, b"fn main() {}");

        let mut tree = TreeEntry::from_dir(base.clone());
        assert!(tree.expanded);
        assert!(tree.expand_path(&sub));
        assert!(tree.find_mut(&sub).is_some_and(|n| n.expanded));

        let mut st = ExplorerState {
            root: Some(tree.clone()),
            selected_path: Some(file),
            ..Default::default()
        };
        assert_eq!(st.active_create_dir().as_deref(), Some(sub.as_path()));
        st.start_new_file();
        assert!(matches!(
            st.inline_input,
            Some((InlineInputMode::NewFile { .. }, _, 5))
        ));

        tree.collapse_all();
        assert!(!tree.find_mut(&sub).unwrap().expanded);
        let _ = fs::remove_dir_all(&base);
    }
}
