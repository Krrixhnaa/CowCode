use crate::icons::{FONT_CODICON, codicon, file_icon};
use crate::theme::{VsTheme, tactile_pill_button};
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Ui,
    vec2,
};
use similar::{ChangeTag, TextDiff};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver};
use std::thread;

static GIT_INSTALLED_CACHE: OnceLock<bool> = OnceLock::new();

fn is_git_installed() -> bool {
    *GIT_INSTALLED_CACHE.get_or_init(|| {
        git_cmd()
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn git_cmd() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitFileStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
}

#[derive(Clone, Debug)]
pub struct GitChange {
    pub path: PathBuf,
    pub rel_path: String,
    pub status: GitFileStatus,
    pub staged: bool,
}

#[derive(Clone, Debug)]
pub struct DiffViewData {
    pub title: String,
    pub path: PathBuf,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug)]
pub struct DiffLine {
    pub tag: DiffLineTag,
    pub old_num: Option<usize>,
    pub new_num: Option<usize>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffLineTag {
    Context,
    Added,
    Deleted,
}

pub enum GitAction {
    None,
    OpenDiff(DiffViewData),
    OpenFile(PathBuf),
    Notify(String),
}

struct GitPollPayload {
    git_installed: bool,
    is_repo: bool,
    branch: String,
    changes: Vec<GitChange>,
    status_map: BTreeMap<PathBuf, GitFileStatus>,
}

pub struct GitState {
    pub git_installed: bool,
    pub is_repo: bool,
    pub branch: String,
    pub changes: Vec<GitChange>,
    pub status_map: BTreeMap<PathBuf, GitFileStatus>,
    pub commit_message: String,
    pub staged_expanded: bool,
    pub changes_expanded: bool,
    pub busy: bool,
    rx: Option<Receiver<GitPollPayload>>,
    op_rx: Option<Receiver<Option<String>>>,
}

impl Default for GitState {
    fn default() -> Self {
        Self {
            git_installed: false,
            is_repo: false,
            branch: String::new(),
            changes: Vec::new(),
            status_map: BTreeMap::new(),
            commit_message: String::new(),
            staged_expanded: true,
            changes_expanded: true,
            busy: false,
            rx: None,
            op_rx: None,
        }
    }
}

impl GitState {
    pub fn refresh(&mut self, root: Option<&Path>, ctx: Option<egui::Context>) {
        let Some(root) = root else {
            self.is_repo = false;
            self.branch.clear();
            self.changes.clear();
            self.status_map.clear();
            return;
        };
        if self.busy {
            return;
        }

        let root_buf = root.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;

        thread::spawn(move || {
            let head_branch = read_git_head_branch(&root_buf);
            let git_ok = is_git_installed();

            if !git_ok || head_branch.is_none() {
                let _ = tx.send(GitPollPayload {
                    git_installed: git_ok,
                    is_repo: head_branch.is_some(),
                    branch: head_branch.unwrap_or_default(),
                    changes: Vec::new(),
                    status_map: BTreeMap::new(),
                });
                if let Some(c) = ctx {
                    c.request_repaint();
                }
                return;
            }

            let status_out = git_cmd()
                .arg("-C")
                .arg(&root_buf)
                .args(["status", "--porcelain=v1", "--branch", "-z"])
                .output();

            let (parsed_branch, changes, status_map) = match status_out {
                Ok(out) if out.status.success() => {
                    parse_git_porcelain_branch_z(&out.stdout, &root_buf)
                }
                _ => {
                    let _ = tx.send(GitPollPayload {
                        git_installed: git_ok,
                        is_repo: false,
                        branch: String::new(),
                        changes: Vec::new(),
                        status_map: BTreeMap::new(),
                    });
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                    return;
                }
            };

            let branch_out = parsed_branch
                .or(head_branch)
                .unwrap_or_else(|| "HEAD".to_string());

            let _ = tx.send(GitPollPayload {
                git_installed: git_ok,
                is_repo: true,
                branch: branch_out,
                changes,
                status_map,
            });
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    pub fn spawn_git_op(
        &mut self,
        root: &Path,
        args: Vec<String>,
        notify_ok: Option<String>,
        ctx: egui::Context,
    ) {
        let root_buf = root.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.op_rx = Some(rx);
        thread::spawn(move || {
            let mut cmd = git_cmd();
            cmd.arg("-C").arg(&root_buf).args(&args);
            let msg = match cmd.output() {
                Ok(out) if out.status.success() => notify_ok,
                Ok(out) => {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    Some(if err.is_empty() {
                        format!("Git exited with {}", out.status)
                    } else {
                        err
                    })
                }
                Err(e) => Some(format!("Git error: {e}")),
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, root: Option<&Path>, ctx: Option<egui::Context>) -> Option<String> {
        if let Some(rx) = &self.rx
            && let Ok(payload) = rx.try_recv()
        {
            self.git_installed = payload.git_installed;
            self.is_repo = payload.is_repo;
            self.branch = payload.branch;
            self.changes = payload.changes;
            self.status_map = payload.status_map;
            self.busy = false;
            self.rx = None;
        }
        if let Some(rx) = &self.op_rx
            && let Ok(msg) = rx.try_recv()
        {
            self.op_rx = None;
            self.refresh(root, ctx);
            return msg;
        }
        None
    }

    pub fn change_count(&self) -> usize {
        self.changes.len()
    }

    pub fn load_head_text(root: &Path, file: &Path) -> Option<String> {
        let rel = file.strip_prefix(root).ok()?;
        let rel_slash = rel.to_string_lossy().replace('\\', "/");
        let out = git_cmd()
            .arg("-C")
            .arg(root)
            .arg("show")
            .arg(format!("HEAD:{rel_slash}"))
            .output()
            .ok()?;
        if out.status.success() {
            Some(
                String::from_utf8_lossy(&out.stdout)
                    .replace("\r\n", "\n")
                    .replace('\r', "\n"),
            )
        } else {
            None
        }
    }

    pub fn build_diff_for_file(root: &Path, file: &Path) -> DiffViewData {
        let too_large = fs::metadata(file).is_ok_and(|m| m.len() > 2 * 1024 * 1024);
        if too_large {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("Diff");
            return DiffViewData {
                title: format!("{name} (Too large for inline diff)"),
                path: file.to_path_buf(),
                lines: vec![DiffLine {
                    tag: DiffLineTag::Context,
                    old_num: Some(1),
                    new_num: Some(1),
                    text: "File exceeds 2 MB inline diff limit.".to_string(),
                }],
            };
        }
        let old = Self::load_head_text(root, file).unwrap_or_default();
        let new = fs::read_to_string(file)
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace('\r', "\n");

        let diff = TextDiff::from_lines(&old, &new);
        let mut lines = Vec::new();
        let mut old_ln = 1usize;
        let mut new_ln = 1usize;
        for ch in diff.iter_all_changes() {
            let txt = ch.value().trim_end_matches('\n').to_string();
            match ch.tag() {
                ChangeTag::Equal => {
                    lines.push(DiffLine {
                        tag: DiffLineTag::Context,
                        old_num: Some(old_ln),
                        new_num: Some(new_ln),
                        text: txt,
                    });
                    old_ln += 1;
                    new_ln += 1;
                }
                ChangeTag::Delete => {
                    lines.push(DiffLine {
                        tag: DiffLineTag::Deleted,
                        old_num: Some(old_ln),
                        new_num: None,
                        text: txt,
                    });
                    old_ln += 1;
                }
                ChangeTag::Insert => {
                    lines.push(DiffLine {
                        tag: DiffLineTag::Added,
                        old_num: None,
                        new_num: Some(new_ln),
                        text: txt,
                    });
                    new_ln += 1;
                }
            }
        }
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("Diff");
        DiffViewData {
            title: format!("{name} (Working Tree)"),
            path: file.to_path_buf(),
            lines,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &VsTheme, root: Option<&Path>) -> GitAction {
        let ctx = ui.ctx().clone();
        if let Some(msg) = self.poll(root, Some(ctx.clone())) {
            return GitAction::Notify(msg);
        }
        let mut action = GitAction::None;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("SOURCE CONTROL")
                    .size(11.0)
                    .color(theme.side_bar_title_fg),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(codicon::REFRESH)
                                .font(FontId::new(14.0, FontFamily::Name(FONT_CODICON.into())))
                                .color(theme.side_bar_fg),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Refresh")
                    .clicked()
                {
                    self.refresh(root, Some(ctx.clone()));
                }
            });
        });

        let Some(root) = root else {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Open a folder to use Source Control.")
                            .size(12.5)
                            .color(theme.muted_fg),
                    );
                });
            return action;
        };

        if !self.git_installed {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    if !self.branch.is_empty() {
                        ui.label(
                            RichText::new(format!("Detected branch from .git/HEAD: {}", self.branch))
                                .size(12.5)
                                .color(theme.side_bar_fg),
                        );
                        ui.add_space(6.0);
                    }
                    let git_bin_name = if cfg!(windows) { "git.exe" } else { "git" };
                    ui.label(
                        RichText::new(format!(
                            "Git CLI (`{git_bin_name}`) was not found on PATH. `.git/HEAD` branch tracking remains active natively."
                        ))
                        .size(12.0)
                        .color(theme.muted_fg),
                    );
                });
            return action;
        }

        if !self.is_repo {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("The folder currently open doesn't have a Git repository.")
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
                        "Initialize Repository",
                        FontId::new(12.5, FontFamily::Proportional),
                        false,
                        None,
                    )
                    .clicked()
                    {
                        self.spawn_git_op(
                            root,
                            vec!["init".into()],
                            Some("Initialized Git repository".into()),
                            ctx.clone(),
                        );
                    }
                });
            return action;
        }

        // Commit box + Commit button
        let mut commit_trigger = false;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                let c_resp = ui.add_sized(
                    vec2(ui.available_width(), 28.0),
                    egui::TextEdit::singleline(&mut self.commit_message)
                        .hint_text("Message (Ctrl+Enter to commit)"),
                );
                if c_resp.has_focus()
                    && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter))
                {
                    commit_trigger = true;
                }
                ui.add_space(6.0);
                let w = ui.available_width().max(120.0);
                let commit_clicked = tactile_pill_button(
                    ui,
                    theme,
                    vec2(w, 28.0),
                    7,
                    true,
                    &format!("{}  Commit", codicon::CHECK),
                    FontId::new(12.5, FontFamily::Proportional),
                    false,
                    None,
                )
                .clicked();
                if commit_clicked || commit_trigger {
                    let msg = self.commit_message.trim().to_string();
                    if msg.is_empty() {
                        action = GitAction::Notify("Enter a commit message first.".to_string());
                    } else {
                        let has_staged = self.changes.iter().any(|c| c.staged);
                        let msg_clone = msg.clone();
                        let root_buf = root.to_path_buf();
                        let (tx, rx) = mpsc::channel();
                        self.op_rx = Some(rx);
                        let ctx2 = ctx.clone();
                        self.commit_message.clear();
                        thread::spawn(move || {
                            if !has_staged {
                                let _ = git_cmd()
                                    .arg("-C")
                                    .arg(&root_buf)
                                    .args(["add", "-A"])
                                    .output();
                            }
                            let res = match git_cmd()
                                .arg("-C")
                                .arg(&root_buf)
                                .args(["commit", "-m", &msg_clone])
                                .output()
                            {
                                Ok(out) if out.status.success() => {
                                    Some("Committed changes.".to_string())
                                }
                                Ok(out) => {
                                    let err =
                                        String::from_utf8_lossy(&out.stderr).trim().to_string();
                                    Some(format!("Commit failed: {err}"))
                                }
                                Err(e) => Some(format!("Git error: {e}")),
                            };
                            let _ = tx.send(res);
                            ctx2.request_repaint();
                        });
                    }
                }
            });

        let staged: Vec<GitChange> = self.changes.iter().filter(|c| c.staged).cloned().collect();
        let unstaged: Vec<GitChange> = self.changes.iter().filter(|c| !c.staged).cloned().collect();
        let mut pending_op: Option<Vec<String>> = None;

        ScrollArea::vertical()
            .id_salt("git_changes_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !staged.is_empty() {
                    if git_group_header(
                        ui,
                        theme,
                        &mut self.staged_expanded,
                        "STAGED CHANGES",
                        staged.len(),
                        codicon::REMOVE,
                        "Unstage All",
                    ) {
                        pending_op = Some(vec!["restore".into(), "--staged".into(), ".".into()]);
                    }

                    if self.staged_expanded {
                        for ch in &staged {
                            let (row_act, git_args) = render_git_row(ui, theme, ch, root);
                            if let Some(a) = git_args {
                                pending_op = Some(a);
                            }
                            if let Some(act) = row_act {
                                action = act;
                            }
                        }
                    }
                }

                if git_group_header(
                    ui,
                    theme,
                    &mut self.changes_expanded,
                    "CHANGES",
                    unstaged.len(),
                    codicon::PLUS,
                    "Stage All",
                ) {
                    pending_op = Some(vec!["add".into(), "-A".into()]);
                }

                if self.changes_expanded {
                    if unstaged.is_empty() && staged.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(RichText::new("No changes").size(12.0).color(theme.muted_fg));
                        });
                    }
                    for ch in &unstaged {
                        let (row_act, git_args) = render_git_row(ui, theme, ch, root);
                        if let Some(a) = git_args {
                            pending_op = Some(a);
                        }
                        if let Some(act) = row_act {
                            action = act;
                        }
                    }
                }
            });

        if let Some(args) = pending_op {
            self.spawn_git_op(root, args, None, ctx);
        }

        action
    }
}

fn git_group_header(
    ui: &mut Ui,
    theme: &VsTheme,
    expanded: &mut bool,
    title: &str,
    count: usize,
    all_icon: char,
    all_tip: &str,
) -> bool {
    let mut clicked_all = false;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            CornerRadius::same(5),
            theme.list_hover_bg,
        );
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
        format!("{title} ({count})"),
        FontId::new(11.0, FontFamily::Proportional),
        theme.side_bar_title_fg,
    );

    let mut btn_clicked = false;
    if resp.hovered() || ui.rect_contains_pointer(rect) {
        let btn_rect = egui::Rect::from_min_size(
            Pos2::new(rect.max.x - 24.0, rect.min.y + 2.0),
            vec2(19.0, 19.0),
        );
        let b_resp = ui.interact(btn_rect, ui.unique_id().with(title), Sense::click());
        if b_resp.hovered() {
            ui.painter()
                .rect_filled(btn_rect, CornerRadius::same(4), theme.list_active_sel_bg);
        }
        ui.painter().text(
            btn_rect.center(),
            Align2::CENTER_CENTER,
            all_icon.to_string(),
            FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
            theme.side_bar_fg,
        );
        if b_resp.on_hover_text(all_tip).clicked() {
            clicked_all = true;
            btn_clicked = true;
        }
    }
    if !btn_clicked && resp.clicked() {
        *expanded = !*expanded;
    }
    clicked_all
}

fn render_git_row(
    ui: &mut Ui,
    theme: &VsTheme,
    ch: &GitChange,
    root: &Path,
) -> (Option<GitAction>, Option<Vec<String>>) {
    let mut act = None;
    let mut git_args = None;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            CornerRadius::same(5),
            theme.list_hover_bg,
        );
    }

    let icon = file_icon(&ch.path, theme.is_light);
    ui.painter().text(
        Pos2::new(rect.min.x + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        icon.glyph.to_string(),
        FontId::new(14.0, FontFamily::Name(icon.font.into())),
        icon.color,
    );

    let (badge, bcol) = match ch.status {
        GitFileStatus::Modified => ("M", theme.git_modified),
        GitFileStatus::Added => ("A", theme.git_added),
        GitFileStatus::Untracked => ("U", theme.git_untracked),
        GitFileStatus::Deleted => ("D", theme.git_deleted),
    };

    let name = ch
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&ch.rel_path);

    let name_clip = Rect::from_min_max(
        Pos2::new(rect.min.x + 36.0, rect.min.y),
        Pos2::new((rect.max.x - 56.0).max(rect.min.x + 56.0), rect.max.y),
    );
    ui.painter().with_clip_rect(name_clip).text(
        Pos2::new(rect.min.x + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::new(13.0, FontFamily::Proportional),
        bcol,
    );
    ui.painter().text(
        Pos2::new(rect.max.x - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        badge,
        FontId::new(11.0, FontFamily::Proportional),
        bcol,
    );

    let mut action_clicked = false;
    if resp.hovered() || ui.rect_contains_pointer(rect) {
        let act_rect = egui::Rect::from_min_size(
            Pos2::new(rect.max.x - 52.0, rect.min.y + 2.0),
            vec2(26.0, 19.0),
        );
        let a_resp = ui.interact(
            act_rect,
            ui.unique_id().with(("git_act", &ch.rel_path, ch.staged)),
            Sense::click(),
        );
        if a_resp.hovered() {
            ui.painter()
                .rect_filled(act_rect, CornerRadius::same(4), theme.list_active_sel_bg);
        }
        let glyph = if ch.staged {
            codicon::REMOVE
        } else {
            codicon::PLUS
        };
        ui.painter().text(
            act_rect.center(),
            Align2::CENTER_CENTER,
            glyph.to_string(),
            FontId::new(13.0, FontFamily::Name(FONT_CODICON.into())),
            theme.side_bar_fg,
        );
        if a_resp
            .on_hover_text(if ch.staged { "Unstage" } else { "Stage" })
            .clicked()
        {
            action_clicked = true;
            git_args = Some(if ch.staged {
                vec!["restore".into(), "--staged".into(), ch.rel_path.clone()]
            } else {
                vec!["add".into(), "--".into(), ch.rel_path.clone()]
            });
        }
    }

    if !action_clicked && resp.clicked() {
        if ch.status == GitFileStatus::Untracked {
            act = Some(GitAction::OpenFile(ch.path.clone()));
        } else {
            act = Some(GitAction::OpenDiff(GitState::build_diff_for_file(
                root, &ch.path,
            )));
        }
    }
    (act, git_args)
}

pub fn render_diff_tab(ui: &mut Ui, diff: &DiffViewData, theme: &VsTheme, font_size: f32) {
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.editor_bg);
    let mono = FontId::new(font_size, FontFamily::Monospace);
    let row_h = (font_size * 1.50).round();

    ui.scope(|ui| {
        ui.set_clip_rect(rect);
        ScrollArea::both()
            .id_salt(("diff_view", &diff.path))
            .auto_shrink([false, false])
            .show_rows(ui, row_h, diff.lines.len(), |ui, range| {
                for line in &diff.lines[range] {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(800.0), row_h),
                        Sense::hover(),
                    );
                    let bg = match line.tag {
                        DiffLineTag::Added => Color32::from_rgba_unmultiplied(46, 160, 67, 45),
                        DiffLineTag::Deleted => Color32::from_rgba_unmultiplied(248, 81, 73, 45),
                        DiffLineTag::Context => Color32::TRANSPARENT,
                    };
                    if bg != Color32::TRANSPARENT {
                        ui.painter().rect_filled(r, CornerRadius::ZERO, bg);
                    }
                    let old_s = line
                        .old_num
                        .map(|n| format!("{n:4}"))
                        .unwrap_or_else(|| "    ".to_string());
                    let new_s = line
                        .new_num
                        .map(|n| format!("{n:4}"))
                        .unwrap_or_else(|| "    ".to_string());
                    let sign = match line.tag {
                        DiffLineTag::Added => "+",
                        DiffLineTag::Deleted => "-",
                        DiffLineTag::Context => " ",
                    };
                    ui.painter().text(
                        Pos2::new(r.min.x + 8.0, r.center().y),
                        Align2::LEFT_CENTER,
                        format!("{old_s} {new_s} {sign} "),
                        mono.clone(),
                        theme.editor_line_number_fg,
                    );
                    ui.painter().text(
                        Pos2::new(r.min.x + 96.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &line.text,
                        mono.clone(),
                        theme.editor_fg,
                    );
                }
            });
    });
}

fn read_git_head_branch(root: &Path) -> Option<String> {
    let mut cur = Some(root);
    while let Some(dir) = cur {
        let head = dir.join(".git").join("HEAD");
        if head.exists() {
            let content = fs::read_to_string(head).ok()?;
            let trimmed = content.trim();
            if let Some(rest) = trimmed.strip_prefix("ref: refs/heads/") {
                return Some(rest.to_string());
            }
            return Some(trimmed.chars().take(8).collect());
        }
        cur = dir.parent();
    }
    None
}

pub fn parse_git_porcelain_branch_z(
    stdout: &[u8],
    root: &Path,
) -> (
    Option<String>,
    Vec<GitChange>,
    BTreeMap<PathBuf, GitFileStatus>,
) {
    let mut branch: Option<String> = None;
    let mut changes = Vec::new();
    let mut status_map = BTreeMap::new();
    let mut skip_next_rename_src = false;

    for rec in stdout.split(|&b| b == 0) {
        if rec.is_empty() {
            continue;
        }
        if skip_next_rename_src {
            skip_next_rename_src = false;
            continue;
        }
        let line = String::from_utf8_lossy(rec);
        if let Some(rest) = line.strip_prefix("## ") {
            let clean = rest.strip_prefix("No commits yet on ").unwrap_or(rest);
            let br = clean.split("...").next().unwrap_or(clean).trim();
            if !br.is_empty() && !br.starts_with("HEAD (") {
                branch = Some(br.to_string());
            }
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let mut chars = line.chars();
        let x = chars.next().unwrap_or(' ');
        let y = chars.next().unwrap_or(' ');
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            skip_next_rename_src = true;
        }
        let rel = line[3..].to_string();
        let abs = root.join(&rel);

        if x == '?' && y == '?' {
            changes.push(GitChange {
                path: abs.clone(),
                rel_path: rel,
                status: GitFileStatus::Untracked,
                staged: false,
            });
            status_map.insert(abs, GitFileStatus::Untracked);
        } else {
            if x != ' ' && x != '?' {
                let st = match x {
                    'A' | 'R' | 'C' => GitFileStatus::Added,
                    'D' => GitFileStatus::Deleted,
                    _ => GitFileStatus::Modified,
                };
                changes.push(GitChange {
                    path: abs.clone(),
                    rel_path: rel.clone(),
                    status: st,
                    staged: true,
                });
                status_map.entry(abs.clone()).or_insert(st);
            }
            if y != ' ' && y != '?' {
                let st = match y {
                    'D' => GitFileStatus::Deleted,
                    _ => GitFileStatus::Modified,
                };
                changes.push(GitChange {
                    path: abs.clone(),
                    rel_path: rel,
                    status: st,
                    staged: false,
                });
                status_map.insert(abs, st);
            }
        }
    }

    (branch, changes, status_map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_branch_renames_and_changes_cleanly() {
        let root = Path::new("repo");
        let raw = b"## main...origin/main\0R  new_name.rs\0old_name.rs\0 M src/lib.rs\0?? untracked.txt\0";
        let (branch, changes, map) = parse_git_porcelain_branch_z(raw, root);
        assert_eq!(branch.as_deref(), Some("main"));
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].rel_path, "new_name.rs");
        assert!(changes[0].staged);
        assert_eq!(changes[1].rel_path, "src/lib.rs");
        assert!(!changes[1].staged);
        assert_eq!(changes[2].status, GitFileStatus::Untracked);
        assert!(!map.contains_key(&root.join("old_name.rs")));
    }
}
