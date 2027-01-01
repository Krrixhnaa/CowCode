use crate::icons::{FONT_CODICON, codicon, file_icon};
use crate::theme::VsTheme;
use egui::{
    Align2, CornerRadius, FontFamily, FontId, Key, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextFormat, Ui, text::LayoutJob, vec2,
};
use ignore::WalkBuilder;
use regex::RegexBuilder;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Clone, Debug)]
pub struct SearchMatch {
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub line_text: String,
}

#[derive(Clone, Debug)]
pub struct SearchFileResult {
    pub path: PathBuf,
    pub rel_path: String,
    pub matches: Vec<SearchMatch>,
    pub expanded: bool,
}

pub enum SearchAction {
    None,
    OpenMatch {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    ReplacedFiles(Vec<PathBuf>),
}

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    pub replace_text: String,
    pub show_replace: bool,
    pub include_glob: String,
    pub exclude_glob: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub searching: bool,
    pub results: Vec<SearchFileResult>,
    pub total_matches: usize,
    pub status_msg: String,
    rx: Option<Receiver<(Vec<SearchFileResult>, usize)>>,
    pub focus_query: bool,
}

impl SearchState {
    pub fn start_search(&mut self, root: Option<&Path>, ctx: egui::Context) {
        let Some(root) = root else {
            self.status_msg = "Open a folder to search across files.".to_string();
            return;
        };
        if self.query.is_empty() {
            self.results.clear();
            self.total_matches = 0;
            self.status_msg.clear();
            return;
        }

        let pattern = if self.use_regex {
            if self.whole_word {
                format!(r"\b(?:{})\b", self.query)
            } else {
                self.query.clone()
            }
        } else {
            let esc = regex::escape(&self.query);
            if self.whole_word {
                format!(r"\b{esc}\b")
            } else {
                esc
            }
        };

        let Ok(re) = RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .build()
        else {
            self.status_msg = "Invalid regular expression".to_string();
            return;
        };

        let root_buf = root.to_path_buf();
        let include = self.include_glob.trim().to_ascii_lowercase();
        let exclude = self.exclude_glob.trim().to_ascii_lowercase();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.searching = true;
        self.status_msg = "Searching...".to_string();

        thread::spawn(move || {
            let mut files_out = Vec::new();
            let mut total = 0usize;

            let walker = WalkBuilder::new(&root_buf)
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
                if !dent.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let path = dent.into_path();
                let rel = path
                    .strip_prefix(&root_buf)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let rel_lower = rel.to_ascii_lowercase();

                if !include.is_empty() && !matches_simple_filters(&rel_lower, &include) {
                    continue;
                }
                if !exclude.is_empty() && matches_simple_filters(&rel_lower, &exclude) {
                    continue;
                }

                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if meta.len() > 2 * 1024 * 1024 {
                    continue;
                }
                let Ok(bytes) = fs::read(&path) else { continue };
                if bytes.iter().take(512).any(|&b| b == 0) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                let mut file_matches = Vec::new();

                for (line_idx, line) in text.lines().enumerate() {
                    for m in re.find_iter(line) {
                        let col = line[..m.start()].chars().count();
                        let len = m.as_str().chars().count();
                        file_matches.push(SearchMatch {
                            line: line_idx,
                            col,
                            len,
                            line_text: line.to_string(),
                        });
                        total += 1;
                        if total >= 5000 {
                            break;
                        }
                    }
                    if total >= 5000 {
                        break;
                    }
                }

                if !file_matches.is_empty() {
                    files_out.push(SearchFileResult {
                        path,
                        rel_path: rel,
                        matches: file_matches,
                        expanded: true,
                    });
                }
                if total >= 5000 {
                    break;
                }
            }

            let _ = tx.send((files_out, total));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx
            && let Ok((res, total)) = rx.try_recv()
        {
            self.searching = false;
            self.total_matches = total;
            self.status_msg = if res.is_empty() {
                "No results found.".to_string()
            } else {
                format!("{total} results in {} files", res.len())
            };
            self.results = res;
            self.rx = None;
        }
    }

    pub fn replace_all_in_workspace(
        &mut self,
        root: Option<&Path>,
        ctx: egui::Context,
    ) -> Vec<PathBuf> {
        if self.results.is_empty() || self.query.is_empty() {
            return Vec::new();
        }
        let pattern = if self.use_regex {
            if self.whole_word {
                format!(r"\b(?:{})\b", self.query)
            } else {
                self.query.clone()
            }
        } else {
            let esc = regex::escape(&self.query);
            if self.whole_word {
                format!(r"\b{esc}\b")
            } else {
                esc
            }
        };
        let Ok(re) = RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .multi_line(true)
            .build()
        else {
            return Vec::new();
        };

        let mut modified_paths = Vec::new();
        for f in &self.results {
            if let Ok(content) = fs::read_to_string(&f.path)
                && re.find(&content).is_some()
            {
                let updated = re
                    .replace_all(&content, self.replace_text.as_str())
                    .into_owned();
                if updated != content && fs::write(&f.path, updated).is_ok() {
                    modified_paths.push(f.path.clone());
                }
            }
        }
        self.start_search(root, ctx);
        modified_paths
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &VsTheme, root: Option<&Path>) -> SearchAction {
        self.poll();
        let ctx = ui.ctx().clone();
        let mut action = SearchAction::None;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("SEARCH")
                    .size(11.0)
                    .color(theme.side_bar_title_fg),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                let clr_resp = ui.add(
                    egui::Button::new(
                        RichText::new(codicon::CLEAR_ALL)
                            .font(FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())))
                            .color(theme.muted_fg),
                    )
                    .frame(false),
                );
                if clr_resp.on_hover_text("Clear Search Results").clicked() {
                    self.query.clear();
                    self.results.clear();
                    self.total_matches = 0;
                    self.status_msg.clear();
                }
            });
        });

        ui.add_space(6.0);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 2))
            .show(ui, |ui| {
                let mut trigger = false;
                ui.horizontal(|ui| {
                    let chev = if self.show_replace {
                        codicon::CHEVRON_DOWN
                    } else {
                        codicon::CHEVRON_RIGHT
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(chev)
                                    .font(FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())))
                                    .color(theme.muted_fg),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        self.show_replace = !self.show_replace;
                    }

                    let resp = ui.add_sized(
                        vec2((ui.available_width() - 68.0).max(80.0), 25.0),
                        egui::TextEdit::singleline(&mut self.query).hint_text("Search"),
                    );
                    if self.focus_query {
                        resp.request_focus();
                        self.focus_query = false;
                    }
                    if resp.changed()
                        || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        trigger = true;
                    }

                    if search_toggle(
                        ui,
                        theme,
                        &mut self.case_sensitive,
                        codicon::CASE_SENSITIVE,
                        "Match Case",
                    ) {
                        trigger = true;
                    }
                    if search_toggle(
                        ui,
                        theme,
                        &mut self.whole_word,
                        codicon::WHOLE_WORD,
                        "Match Whole Word",
                    ) {
                        trigger = true;
                    }
                    if search_toggle(
                        ui,
                        theme,
                        &mut self.use_regex,
                        codicon::REGEX,
                        "Use Regular Expression",
                    ) {
                        trigger = true;
                    }
                });

                if self.show_replace {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        let rep_resp = ui.add_sized(
                            vec2((ui.available_width() - 28.0).max(80.0), 25.0),
                            egui::TextEdit::singleline(&mut self.replace_text).hint_text("Replace"),
                        );
                        let rep_enter =
                            rep_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let rep_btn = ui.add(
                            egui::Button::new(
                                RichText::new(codicon::REPLACE_ALL)
                                    .font(FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())))
                                    .color(theme.side_bar_fg),
                            )
                            .frame(false),
                        );
                        if rep_btn.on_hover_text("Replace All in Workspace").clicked() || rep_enter
                        {
                            let changed = self.replace_all_in_workspace(root, ctx.clone());
                            if !changed.is_empty() {
                                action = SearchAction::ReplacedFiles(changed);
                            }
                        }
                    });
                }

                ui.add_space(4.0);
                ui.add_sized(
                    vec2(ui.available_width(), 23.0),
                    egui::TextEdit::singleline(&mut self.include_glob)
                        .hint_text("files to include (e.g. .cpp, .rs, src/)"),
                );
                ui.add_space(3.0);
                ui.add_sized(
                    vec2(ui.available_width(), 23.0),
                    egui::TextEdit::singleline(&mut self.exclude_glob)
                        .hint_text("files to exclude"),
                );

                if trigger {
                    self.start_search(root, ctx);
                }

                ui.add_space(6.0);
                if !self.status_msg.is_empty() {
                    ui.label(
                        RichText::new(&self.status_msg)
                            .size(11.5)
                            .color(theme.muted_fg),
                    );
                }
            });

        ui.add_space(4.0);
        ScrollArea::vertical()
            .id_salt("search_results_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for f in &mut self.results {
                    let (f_rect, f_resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::click());
                    if f_resp.hovered() {
                        ui.painter().rect_filled(
                            f_rect.shrink2(vec2(4.0, 1.0)),
                            CornerRadius::same(6),
                            theme.list_hover_bg,
                        );
                    }
                    let chev = if f.expanded {
                        codicon::CHEVRON_DOWN
                    } else {
                        codicon::CHEVRON_RIGHT
                    };
                    ui.painter().text(
                        Pos2::new(f_rect.min.x + 8.0, f_rect.center().y),
                        Align2::LEFT_CENTER,
                        chev.to_string(),
                        FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
                        theme.muted_fg,
                    );
                    let icon = file_icon(&f.path, theme.is_light);
                    ui.painter().text(
                        Pos2::new(f_rect.min.x + 24.0, f_rect.center().y),
                        Align2::LEFT_CENTER,
                        icon.glyph.to_string(),
                        FontId::new(14.0, FontFamily::Name(icon.font.into())),
                        icon.color,
                    );
                    let path_clip = Rect::from_min_max(
                        Pos2::new(f_rect.min.x + 42.0, f_rect.min.y),
                        Pos2::new((f_rect.max.x - 34.0).max(f_rect.min.x + 60.0), f_rect.max.y),
                    );
                    ui.painter().with_clip_rect(path_clip).text(
                        Pos2::new(f_rect.min.x + 42.0, f_rect.center().y),
                        Align2::LEFT_CENTER,
                        &f.rel_path,
                        FontId::new(12.5, FontFamily::Proportional),
                        theme.side_bar_fg,
                    );

                    let badge = format!("{}", f.matches.len());
                    let b_rect = Rect::from_min_size(
                        Pos2::new(f_rect.max.x - 28.0, f_rect.center().y - 8.0),
                        vec2(22.0, 16.0),
                    );
                    ui.painter().rect_filled(
                        b_rect,
                        CornerRadius::same(8),
                        theme.button_secondary_bg,
                    );
                    ui.painter().text(
                        b_rect.center(),
                        Align2::CENTER_CENTER,
                        badge,
                        FontId::new(10.5, FontFamily::Proportional),
                        theme.side_bar_fg,
                    );

                    if f_resp.clicked() {
                        f.expanded = !f.expanded;
                    }

                    if f.expanded {
                        for m in &f.matches {
                            let (m_rect, m_resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 21.0),
                                Sense::click(),
                            );
                            if m_resp.hovered() {
                                ui.painter().rect_filled(
                                    m_rect.shrink2(vec2(6.0, 1.0)),
                                    CornerRadius::same(5),
                                    theme.list_hover_bg,
                                );
                            }

                            let trimmed = m.line_text.trim_start();
                            let lead_ws = m.line_text.chars().count() - trimmed.chars().count();
                            let mut job = LayoutJob::default();
                            job.append(
                                &format!("{}: ", m.line + 1),
                                0.0,
                                TextFormat {
                                    font_id: FontId::new(11.5, FontFamily::Monospace),
                                    color: theme.muted_fg,
                                    ..Default::default()
                                },
                            );

                            let rel_col = m.col.saturating_sub(lead_ws);
                            let byte_s = char_idx_to_byte(trimmed, rel_col);
                            let byte_e = char_idx_to_byte(trimmed, rel_col + m.len);
                            let byte_end_clip = char_idx_to_byte(trimmed, rel_col + m.len + 60);
                            let before = &trimmed[..byte_s];
                            let mid = &trimmed[byte_s..byte_e];
                            let after = &trimmed[byte_e..byte_end_clip];

                            job.append(
                                before,
                                0.0,
                                TextFormat {
                                    font_id: FontId::new(12.0, FontFamily::Monospace),
                                    color: theme.side_bar_fg,
                                    ..Default::default()
                                },
                            );
                            job.append(
                                mid,
                                0.0,
                                TextFormat {
                                    font_id: FontId::new(12.0, FontFamily::Monospace),
                                    color: theme.tab_active_fg,
                                    background: theme.editor_find_match_bg,
                                    ..Default::default()
                                },
                            );
                            job.append(
                                after,
                                0.0,
                                TextFormat {
                                    font_id: FontId::new(12.0, FontFamily::Monospace),
                                    color: theme.side_bar_fg,
                                    ..Default::default()
                                },
                            );

                            let g = ui.painter().layout_job(job);
                            ui.painter().with_clip_rect(m_rect).galley(
                                Pos2::new(
                                    m_rect.min.x + 28.0,
                                    m_rect.center().y - g.size().y * 0.5,
                                ),
                                g,
                                theme.side_bar_fg,
                            );

                            if m_resp.clicked() {
                                action = SearchAction::OpenMatch {
                                    path: f.path.clone(),
                                    line: m.line,
                                    col: m.col,
                                };
                            }
                        }
                    }
                }
            });

        action
    }
}

fn search_toggle(ui: &mut Ui, theme: &VsTheme, val: &mut bool, glyph: char, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 22.0), Sense::click());
    if *val || resp.hovered() {
        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            if *val {
                theme.input_option_active_bg
            } else {
                theme.list_hover_bg
            },
            if *val {
                Stroke::new(1.0, theme.input_option_active_border)
            } else {
                Stroke::NONE
            },
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(12.5, FontFamily::Name(FONT_CODICON.into())),
        if *val {
            theme.tab_active_fg
        } else {
            theme.muted_fg
        },
    );
    if resp.on_hover_text(tooltip).clicked() {
        *val = !*val;
        return true;
    }
    false
}

fn char_idx_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn matches_simple_filters(rel_lower: &str, filter: &str) -> bool {
    filter.split(',').any(|part| {
        let p = part.trim().trim_start_matches('*');
        !p.is_empty() && rel_lower.contains(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_glob_filter_and_byte_slice_work() {
        assert!(matches_simple_filters("src/main.rs", "*.rs, *.toml"));
        assert!(!matches_simple_filters("src/main.rs", "*.cpp, *.h"));
        assert_eq!(char_idx_to_byte("ab\u{00e9}cd", 3), "ab\u{00e9}".len());
    }
}
