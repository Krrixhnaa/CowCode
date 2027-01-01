use crate::anim::ease_out_cubic;
use crate::icons::{FONT_CODICON, codicon, file_icon};
use crate::theme::{VsTheme, paint_liquid_glass_panel};
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Key, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, TextFormat, text::CCursor, text::CCursorRange, text::LayoutJob, vec2,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteMode {
    Closed,
    QuickOpen,
    CommandPalette,
    GoToLine,
}

#[derive(Clone, Debug)]
pub struct CommandDef {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub shortcut: &'static str,
}

pub const COMMANDS: &[CommandDef] = &[
    CommandDef {
        id: "run.cpp_or_project",
        label: "Run Active File / Project",
        category: "Run",
        shortcut: "F5",
    },
    CommandDef {
        id: "file.open_folder",
        label: "Open Folder...",
        category: "File",
        shortcut: "Ctrl+K Ctrl+O",
    },
    CommandDef {
        id: "file.open_file",
        label: "Open File...",
        category: "File",
        shortcut: "Ctrl+O",
    },
    CommandDef {
        id: "file.new_file",
        label: "New Text File",
        category: "File",
        shortcut: "Ctrl+N",
    },
    CommandDef {
        id: "file.save",
        label: "Save",
        category: "File",
        shortcut: "Ctrl+S",
    },
    CommandDef {
        id: "file.save_as",
        label: "Save As...",
        category: "File",
        shortcut: "Ctrl+Shift+S",
    },
    CommandDef {
        id: "file.save_all",
        label: "Save All",
        category: "File",
        shortcut: "",
    },
    CommandDef {
        id: "file.close_tab",
        label: "Close Editor",
        category: "File",
        shortcut: "Ctrl+W",
    },
    CommandDef {
        id: "view.split_right",
        label: "Split Editor Right",
        category: "View",
        shortcut: "Ctrl+\\",
    },
    CommandDef {
        id: "view.toggle_sidebar",
        label: "Toggle Primary Side Bar Visibility",
        category: "View",
        shortcut: "Ctrl+B",
    },
    CommandDef {
        id: "view.toggle_panel",
        label: "Toggle Panel",
        category: "View",
        shortcut: "Ctrl+J",
    },
    CommandDef {
        id: "view.toggle_terminal",
        label: "Toggle Terminal",
        category: "Terminal",
        shortcut: "Ctrl+`",
    },
    CommandDef {
        id: "terminal.new",
        label: "Create New Terminal",
        category: "Terminal",
        shortcut: "Ctrl+Shift+`",
    },
    CommandDef {
        id: "view.explorer",
        label: "Show Explorer",
        category: "View",
        shortcut: "Ctrl+Shift+E",
    },
    CommandDef {
        id: "view.search",
        label: "Show Search",
        category: "View",
        shortcut: "Ctrl+Shift+F",
    },
    CommandDef {
        id: "view.git",
        label: "Show Source Control",
        category: "View",
        shortcut: "Ctrl+Shift+G",
    },
    CommandDef {
        id: "view.run",
        label: "Show Run and Debug",
        category: "View",
        shortcut: "Ctrl+Shift+D",
    },
    CommandDef {
        id: "view.extensions",
        label: "Show Themes & Extensions",
        category: "View",
        shortcut: "Ctrl+Shift+X",
    },
    CommandDef {
        id: "view.minimap",
        label: "Toggle Minimap",
        category: "View",
        shortcut: "",
    },
    CommandDef {
        id: "view.whitespace",
        label: "Toggle Render Whitespace",
        category: "View",
        shortcut: "",
    },
    CommandDef {
        id: "view.zoom_in",
        label: "Zoom In",
        category: "View",
        shortcut: "Ctrl+=",
    },
    CommandDef {
        id: "view.zoom_out",
        label: "Zoom Out",
        category: "View",
        shortcut: "Ctrl+-",
    },
    CommandDef {
        id: "edit.find",
        label: "Find in File",
        category: "Edit",
        shortcut: "Ctrl+F",
    },
    CommandDef {
        id: "edit.replace",
        label: "Replace in File",
        category: "Edit",
        shortcut: "Ctrl+H",
    },
    CommandDef {
        id: "edit.comment",
        label: "Toggle Line Comment",
        category: "Edit",
        shortcut: "Ctrl+/",
    },
    CommandDef {
        id: "go.line",
        label: "Go to Line/Column...",
        category: "Go",
        shortcut: "Ctrl+G",
    },
    CommandDef {
        id: "go.file",
        label: "Go to File...",
        category: "Go",
        shortcut: "Ctrl+P",
    },
    CommandDef {
        id: "run.cargo_check",
        label: "Run Cargo Check (Diagnostics)",
        category: "Cargo",
        shortcut: "",
    },
    CommandDef {
        id: "run.cargo_test",
        label: "Run Cargo Test in Terminal",
        category: "Cargo",
        shortcut: "",
    },
    CommandDef {
        id: "git.refresh",
        label: "Git: Refresh Status",
        category: "Git",
        shortcut: "",
    },
    CommandDef {
        id: "theme.liquid_glass_dark",
        label: "Theme: CowCode Liquid Glass",
        category: "Preferences",
        shortcut: "",
    },
    CommandDef {
        id: "theme.liquid_glass_light",
        label: "Theme: CowCode Frosted Light",
        category: "Preferences",
        shortcut: "",
    },
    CommandDef {
        id: "theme.dark_modern",
        label: "Theme: Dark Modern",
        category: "Preferences",
        shortcut: "",
    },
    CommandDef {
        id: "theme.dark_2026",
        label: "Theme: 2026 Dark",
        category: "Preferences",
        shortcut: "",
    },
    CommandDef {
        id: "theme.dark_plus",
        label: "Theme: Dark+ (Visual Studio)",
        category: "Preferences",
        shortcut: "",
    },
    CommandDef {
        id: "theme.light_modern",
        label: "Theme: Light Modern",
        category: "Preferences",
        shortcut: "",
    },
    CommandDef {
        id: "prefs.settings",
        label: "Open Settings (UI)",
        category: "Preferences",
        shortcut: "Ctrl+,",
    },
    CommandDef {
        id: "help.welcome",
        label: "Welcome",
        category: "Help",
        shortcut: "",
    },
];

pub enum PaletteResult {
    None,
    Closed,
    OpenFile(PathBuf),
    RunCommand(&'static str),
    GoToLine(usize),
}

pub struct PaletteState {
    pub mode: PaletteMode,
    pub query: String,
    pub selected: usize,
    pub focus_input: bool,
    scroll_to_selected: bool,
    opened_at: Instant,
    cached_quick_key: Option<(String, usize)>,
    cached_quick_items: Vec<(PathBuf, String, String)>,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self {
            mode: PaletteMode::Closed,
            query: String::new(),
            selected: 0,
            focus_input: false,
            scroll_to_selected: false,
            opened_at: Instant::now(),
            cached_quick_key: None,
            cached_quick_items: Vec::new(),
        }
    }
}

impl PaletteState {
    pub fn is_open(&self) -> bool {
        self.mode != PaletteMode::Closed
    }

    pub fn open(&mut self, mode: PaletteMode) {
        self.mode = mode;
        self.query = match mode {
            PaletteMode::CommandPalette => ">".to_string(),
            PaletteMode::GoToLine => ":".to_string(),
            PaletteMode::QuickOpen | PaletteMode::Closed => String::new(),
        };
        self.selected = 0;
        self.focus_input = true;
        self.scroll_to_selected = false;
        self.opened_at = Instant::now();
    }

    pub fn close(&mut self) {
        self.mode = PaletteMode::Closed;
        self.query.clear();
        self.cached_quick_key = None;
        self.cached_quick_items.clear();
        self.cached_quick_items.shrink_to_fit();
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        theme: &VsTheme,
        workspace_root: Option<&Path>,
        files: &[PathBuf],
        smooth: bool,
    ) -> PaletteResult {
        if self.mode == PaletteMode::Closed {
            return PaletteResult::None;
        }
        let mut result = PaletteResult::None;

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close();
            return PaletteResult::Closed;
        }

        let t = if smooth {
            ease_out_cubic(self.opened_at.elapsed().as_secs_f32() / 0.16)
        } else {
            1.0
        };
        if t < 1.0 {
            ctx.request_repaint();
        }

        let screen = ctx.content_rect();
        let width = (screen.width() * 0.54).clamp(400.0, 650.0);
        let y_pos = 44.0 + (1.0 - t) * -14.0;
        let pos = Pos2::new((screen.width() - width) * 0.5, y_pos);

        let effective_mode = if self.query.starts_with('>') {
            PaletteMode::CommandPalette
        } else if self.query.starts_with(':') {
            PaletteMode::GoToLine
        } else {
            PaletteMode::QuickOpen
        };

        let area_resp = egui::Area::new(egui::Id::unique("cowcode_quick_input"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme.glass_popup_bg)
                    .stroke(Stroke::new(1.0, theme.glass_rim))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(135),
                    })
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        let hint = match effective_mode {
                            PaletteMode::CommandPalette => "Type a command...",
                            PaletteMode::GoToLine => "Type a line number to go to (e.g. :42)",
                            _ => "Search files by name (prefix '>' for commands, ':' for line)",
                        };

                        let input_id = egui::Id::unique("quick_input_box");
                        let mut te_out = egui::TextEdit::singleline(&mut self.query)
                            .id(input_id)
                            .hint_text(hint)
                            .desired_width(width - 20.0)
                            .show(ui);

                        if self.focus_input {
                            te_out.response.request_focus();
                            // Put caret at END instead of selecting the '>' or ':' prefix!
                            let end = CCursor::new(self.query.chars().count());
                            te_out
                                .state
                                .cursor
                                .set_char_range(Some(CCursorRange::one(end)));
                            te_out.state.store(ctx, input_id);
                            self.focus_input = false;
                        }
                        if te_out.response.changed() {
                            self.selected = 0;
                            self.scroll_to_selected = true;
                        }

                        ui.add_space(6.0);

                        match effective_mode {
                            PaletteMode::GoToLine => {
                                let num_str = self.query.trim_start_matches(':').trim();
                                if let Ok(line_1) = num_str.parse::<usize>()
                                    && line_1 > 0
                                {
                                    ui.label(
                                        RichText::new(format!(
                                            "Press Enter to jump to line {line_1}"
                                        ))
                                        .size(12.5)
                                        .color(theme.list_highlight_fg),
                                    );
                                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                                        result = PaletteResult::GoToLine(line_1.saturating_sub(1));
                                        self.close();
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(
                                            "Type a line number between 1 and buffer length",
                                        )
                                        .size(12.5)
                                        .color(theme.muted_fg),
                                    );
                                }
                            }
                            PaletteMode::CommandPalette => {
                                let filter = self.query.trim_start_matches('>').trim();
                                let mut scored: Vec<(usize, &CommandDef, Vec<usize>)> = COMMANDS
                                    .iter()
                                    .filter_map(|cmd| {
                                        let full = format!("{}: {}", cmd.category, cmd.label);
                                        fuzzy_match(&full, filter)
                                            .map(|(score, idxs)| (score, cmd, idxs))
                                    })
                                    .collect();
                                scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                let total = scored.len();
                                if total > 0 {
                                    if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                                        self.selected = (self.selected + 1) % total;
                                        self.scroll_to_selected = true;
                                    }
                                    if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                                        self.selected =
                                            self.selected.checked_sub(1).unwrap_or(total - 1);
                                        self.scroll_to_selected = true;
                                    }
                                }
                                if self.selected >= total {
                                    self.selected = 0;
                                }

                                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                                if enter && !scored.is_empty() {
                                    result = PaletteResult::RunCommand(scored[self.selected].1.id);
                                    self.close();
                                    return;
                                }

                                let scroll_this = self.scroll_to_selected;
                                self.scroll_to_selected = false;

                                ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                                    for (idx, (_, cmd, match_idxs)) in
                                        scored.iter().take(60).enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        let (row_rect, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 26.0),
                                            Sense::click(),
                                        );
                                        if is_sel {
                                            paint_liquid_glass_panel(
                                                ui.painter(),
                                                row_rect,
                                                CornerRadius::same(7),
                                                theme.list_active_sel_bg,
                                                theme,
                                            );
                                            if scroll_this {
                                                resp.scroll_to_me(Some(egui::Align::Center));
                                            }
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(
                                                row_rect,
                                                CornerRadius::same(7),
                                                theme.list_hover_bg,
                                            );
                                        }

                                        let full = format!("{}: {}", cmd.category, cmd.label);
                                        let job = highlight_fuzzy_job(
                                            &full,
                                            match_idxs,
                                            FontId::new(13.0, FontFamily::Proportional),
                                            if is_sel {
                                                theme.list_active_sel_fg
                                            } else {
                                                theme.side_bar_fg
                                            },
                                            theme.list_highlight_fg,
                                        );
                                        let g = ui.painter().layout_job(job);
                                        let text_max_x = if cmd.shortcut.is_empty() {
                                            row_rect.max.x - 10.0
                                        } else {
                                            (row_rect.max.x - 125.0).max(row_rect.min.x + 80.0)
                                        };
                                        let clip = Rect::from_min_max(
                                            Pos2::new(row_rect.min.x + 10.0, row_rect.min.y),
                                            Pos2::new(text_max_x, row_rect.max.y),
                                        );
                                        ui.painter().with_clip_rect(clip).galley(
                                            Pos2::new(
                                                row_rect.min.x + 10.0,
                                                row_rect.center().y - g.size().y * 0.5,
                                            ),
                                            g,
                                            theme.side_bar_fg,
                                        );

                                        if !cmd.shortcut.is_empty() {
                                            ui.painter().text(
                                                Pos2::new(
                                                    row_rect.max.x - 10.0,
                                                    row_rect.center().y,
                                                ),
                                                Align2::RIGHT_CENTER,
                                                cmd.shortcut,
                                                FontId::new(11.0, FontFamily::Monospace),
                                                theme.muted_fg,
                                            );
                                        }
                                        if resp.clicked() {
                                            result = PaletteResult::RunCommand(cmd.id);
                                            self.close();
                                        }
                                    }
                                });
                            }
                            PaletteMode::QuickOpen | PaletteMode::Closed => {
                                let filter = self.query.trim().to_string();
                                let cache_key = (filter.clone(), files.len());
                                if self.cached_quick_key.as_ref() != Some(&cache_key) {
                                    let mut scored: Vec<(usize, PathBuf, String, String)> = files
                                        .iter()
                                        .filter_map(|p| {
                                            let rel = workspace_root
                                                .and_then(|r| p.strip_prefix(r).ok())
                                                .unwrap_or(p.as_path());
                                            let rel_str = rel.to_string_lossy().replace('\\', "/");
                                            fuzzy_match(&rel_str, &filter).map(|(s, _)| {
                                                let name = p
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("")
                                                    .to_string();
                                                let dir = rel
                                                    .parent()
                                                    .map(|d| d.to_string_lossy().replace('\\', "/"))
                                                    .unwrap_or_default();
                                                (s, p.clone(), name, dir)
                                            })
                                        })
                                        .collect();
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                    scored.truncate(60);
                                    self.cached_quick_items = scored
                                        .into_iter()
                                        .map(|(_, p, name, dir)| (p, name, dir))
                                        .collect();
                                    self.cached_quick_key = Some(cache_key);
                                }

                                let total = self.cached_quick_items.len();
                                if total > 0 {
                                    if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                                        self.selected = (self.selected + 1) % total;
                                        self.scroll_to_selected = true;
                                    }
                                    if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                                        self.selected =
                                            self.selected.checked_sub(1).unwrap_or(total - 1);
                                        self.scroll_to_selected = true;
                                    }
                                }
                                if self.selected >= total {
                                    self.selected = 0;
                                }

                                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                                if enter && !self.cached_quick_items.is_empty() {
                                    let chosen = self.cached_quick_items[self.selected].0.clone();
                                    result = PaletteResult::OpenFile(chosen);
                                    self.close();
                                    return;
                                }

                                let scroll_this = self.scroll_to_selected;
                                self.scroll_to_selected = false;

                                let mut open_clicked: Option<PathBuf> = None;
                                ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                                    if self.cached_quick_items.is_empty() {
                                        ui.label(
                                            RichText::new("No matching results")
                                                .size(12.5)
                                                .color(theme.muted_fg),
                                        );
                                    }
                                    for (idx, (path, name, dir)) in
                                        self.cached_quick_items.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        let (row_rect, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 26.0),
                                            Sense::click(),
                                        );
                                        if is_sel {
                                            paint_liquid_glass_panel(
                                                ui.painter(),
                                                row_rect,
                                                CornerRadius::same(7),
                                                theme.list_active_sel_bg,
                                                theme,
                                            );
                                            if scroll_this {
                                                resp.scroll_to_me(Some(egui::Align::Center));
                                            }
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(
                                                row_rect,
                                                CornerRadius::same(7),
                                                theme.list_hover_bg,
                                            );
                                        }

                                        let icon = file_icon(path, theme.is_light);
                                        ui.painter().text(
                                            Pos2::new(row_rect.min.x + 10.0, row_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            icon.glyph.to_string(),
                                            FontId::new(14.5, FontFamily::Name(icon.font.into())),
                                            icon.color,
                                        );

                                        let name_col = if is_sel {
                                            theme.list_active_sel_fg
                                        } else {
                                            theme.side_bar_fg
                                        };
                                        let name_g = ui.painter().layout_no_wrap(
                                            name.clone(),
                                            FontId::new(13.0, FontFamily::Proportional),
                                            name_col,
                                        );
                                        let name_x = row_rect.min.x + 30.0;
                                        let name_w = name_g.size().x;
                                        let name_clip = Rect::from_min_max(
                                            Pos2::new(name_x, row_rect.min.y),
                                            Pos2::new(
                                                (row_rect.max.x - 12.0).max(name_x + 40.0),
                                                row_rect.max.y,
                                            ),
                                        );
                                        ui.painter().with_clip_rect(name_clip).galley(
                                            Pos2::new(
                                                name_x,
                                                row_rect.center().y - name_g.size().y * 0.5,
                                            ),
                                            name_g,
                                            name_col,
                                        );

                                        if !dir.is_empty() {
                                            let dir_x = name_x + name_w + 10.0;
                                            let dir_clip = Rect::from_min_max(
                                                Pos2::new(dir_x, row_rect.min.y),
                                                Pos2::new(
                                                    (row_rect.max.x - 10.0).max(dir_x),
                                                    row_rect.max.y,
                                                ),
                                            );
                                            if dir_clip.width() > 24.0 {
                                                ui.painter().with_clip_rect(dir_clip).text(
                                                    Pos2::new(dir_x, row_rect.center().y),
                                                    Align2::LEFT_CENTER,
                                                    dir,
                                                    FontId::new(11.5, FontFamily::Proportional),
                                                    theme.muted_fg,
                                                );
                                            }
                                        }

                                        if resp.clicked() {
                                            open_clicked = Some(path.clone());
                                        }
                                    }
                                });
                                if let Some(p) = open_clicked {
                                    result = PaletteResult::OpenFile(p);
                                    self.close();
                                }
                            }
                        }
                    });
            });

        // Close when clicking outside
        if ctx.input(|i| i.pointer.any_pressed())
            && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            && !area_resp.response.rect.contains(pos)
            && !self.focus_input
            && self.opened_at.elapsed().as_millis() > 80
        {
            self.close();
            if matches!(result, PaletteResult::None) {
                result = PaletteResult::Closed;
            }
        }

        let _ = codicon::SEARCH;
        let _ = FONT_CODICON;
        result
    }
}

pub fn fuzzy_match(text: &str, query: &str) -> Option<(usize, Vec<usize>)> {
    if query.is_empty() {
        return Some((1, Vec::new()));
    }
    let t_chars: Vec<char> = text.chars().collect();
    let q_chars: Vec<char> = query.to_ascii_lowercase().chars().collect();
    let lower_text = text.to_ascii_lowercase();
    let lower_query: String = q_chars.iter().collect();

    let mut matched = Vec::with_capacity(q_chars.len());
    let mut qi = 0usize;
    let mut score = 100usize;
    let mut prev_match = None;

    for (ti, &tc) in t_chars.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        if tc.to_ascii_lowercase() == q_chars[qi] {
            matched.push(ti);
            if prev_match == Some(ti.saturating_sub(1)) {
                score += 24;
            }
            if ti == 0 || matches!(t_chars[ti - 1], '/' | '\\' | '_' | '-' | '.' | ' ' | ':') {
                score += 20;
            }
            prev_match = Some(ti);
            qi += 1;
        }
    }

    if qi != q_chars.len() {
        return None;
    }

    let basename = lower_text.rsplit(['/', '\\']).next().unwrap_or(&lower_text);
    if basename.starts_with(&lower_query) {
        score += 90;
    } else if basename.contains(&lower_query) {
        score += 55;
    } else if lower_text.contains(&lower_query) {
        score += 25;
    }

    Some((score.saturating_sub(t_chars.len() / 3), matched))
}

fn highlight_fuzzy_job(
    text: &str,
    matched: &[usize],
    font_id: FontId,
    normal_col: Color32,
    hl_col: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (idx, ch) in text.chars().enumerate() {
        let is_hl = matched.contains(&idx);
        let mut s = [0u8; 4];
        let str_slice = ch.encode_utf8(&mut s);
        job.append(
            str_slice,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: if is_hl { hl_col } else { normal_col },
                ..Default::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matcher_ranks_prefix_and_boundary_matches() {
        let m1 = fuzzy_match("src/workbench/app.rs", "app");
        let m2 = fuzzy_match("src/a_long_prefix_path_p.rs", "app");
        assert!(m1.is_some());
        assert!(m2.is_some());
        assert!(m1.unwrap().0 > m2.unwrap().0);
        assert!(fuzzy_match("src/main.rs", "xyz").is_none());

        // Verify no duplicate or empty commands exist in Command Palette
        let mut seen = std::collections::HashSet::new();
        for c in COMMANDS {
            assert!(!c.id.is_empty() && !c.label.is_empty() && !c.category.is_empty());
            assert!(seen.insert(c.id), "duplicate command id: {}", c.id);
        }
    }
}
