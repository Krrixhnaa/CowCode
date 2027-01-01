use crate::theme::{VsTheme, VsThemeKind};
use egui::Color32;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::thread;
use syntect::highlighting::ScopeSelectors;
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

const CHECKPOINT_STRIDE: usize = 32;
const MAX_CACHED_LINES: usize = 160;
const MAX_CHUNKS_PER_FRAME: usize = 16;
const MAX_HIGHLIGHT_LINE_BYTES: usize = 8192;

fn fnv1a_step(hash: &mut u64, s: &str) {
    for &b in s.as_bytes() {
        *hash ^= b as u64;
        *hash = hash.wrapping_mul(0x100000001b3);
    }
    *hash ^= 0xff;
    *hash = hash.wrapping_mul(0x100000001b3);
}

static SHARED_SYNTAX_SET: OnceLock<Arc<SyntaxSet>> = OnceLock::new();
static SYNTAX_LOADER_STARTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct StyledSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub color: Color32,
    pub italic: bool,
    pub bold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraLang {
    Toml,
    PowerShell,
    Diff,
    Env,
}

pub struct SyntaxEngine {
    sync_fallback_active: bool,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    /// Non-blocking startup initialization: begins decompressing TextMate grammars
    /// on a background thread so the first frame paints immediately.
    pub fn new() -> Self {
        Self {
            sync_fallback_active: SHARED_SYNTAX_SET.get().is_none(),
        }
    }

    pub fn spawn_background_loader(ctx: egui::Context) {
        if SHARED_SYNTAX_SET.get().is_some()
            || SYNTAX_LOADER_STARTED.swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return;
        }
        thread::spawn(move || {
            let _ = SHARED_SYNTAX_SET.get_or_init(|| Arc::new(SyntaxSet::load_defaults_newlines()));
            ctx.request_repaint();
        });
    }

    pub fn needs_syntect_for_path(&self, path: Option<&Path>) -> bool {
        let Some(p) = path else {
            return false;
        };
        if self.extra_lang(Some(p)).is_some() {
            return false;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        !matches!(ext.as_str(), "" | "txt" | "log")
    }

    pub fn syntax_set(&self) -> Option<&SyntaxSet> {
        SHARED_SYNTAX_SET.get().map(|arc| arc.as_ref())
    }

    /// Returns true once on the transition when background SyntaxSet finishes loading.
    pub fn poll_ready(&mut self) -> bool {
        if self.sync_fallback_active && SHARED_SYNTAX_SET.get().is_some() {
            self.sync_fallback_active = false;
            return true;
        }
        false
    }

    #[cfg(test)]
    pub fn ensure_loaded_for_test(&mut self) {
        let _ = SHARED_SYNTAX_SET.get_or_init(|| Arc::new(SyntaxSet::load_defaults_newlines()));
        self.sync_fallback_active = false;
    }

    pub fn language_name(&self, path: Option<&Path>) -> &'static str {
        let Some(p) = path else {
            return "Plain Text";
        };
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match name.as_str() {
            "cargo.toml" => return "TOML",
            "dockerfile" | "containerfile" => return "Dockerfile",
            "makefile" | "gnumakefile" => return "Makefile",
            "cmakelists.txt" => return "CMake",
            ".gitignore" | ".gitattributes" | ".env" => return "Properties",
            _ => {}
        }

        match ext.as_str() {
            "rs" => "Rust",
            "ts" | "mts" | "cts" => "TypeScript",
            "tsx" => "TypeScript React",
            "js" | "mjs" | "cjs" => "JavaScript",
            "jsx" => "JavaScript React",
            "py" | "pyw" | "pyi" => "Python",
            "toml" => "TOML",
            "json" | "jsonc" | "jsonl" => "JSON",
            "yaml" | "yml" => "YAML",
            "md" | "markdown" => "Markdown",
            "html" | "htm" => "HTML",
            "css" => "CSS",
            "scss" | "sass" => "SCSS",
            "c" => "C",
            "h" | "hpp" | "hh" | "hxx" | "h++" | "cpp" | "cc" | "cxx" | "c++" => "C++",
            "cs" => "C#",
            "go" => "Go",
            "java" => "Java",
            "kt" | "kts" => "Kotlin",
            "rb" => "Ruby",
            "php" => "PHP",
            "lua" => "Lua",
            "sh" | "bash" | "zsh" => "Shell Script",
            "ps1" | "psm1" | "psd1" => "PowerShell",
            "bat" | "cmd" => "Batch",
            "sql" => "SQL",
            "xml" | "svg" => "XML",
            "diff" | "patch" => "Diff",
            "ini" | "cfg" | "conf" | "env" => "INI",
            "txt" | "log" => "Plain Text",
            _ => self
                .find_syntax(Some(p))
                .map(|(_, s)| leak_or_static_name(&s.name))
                .unwrap_or("Plain Text"),
        }
    }

    pub fn comment_prefix(&self, path: Option<&Path>) -> &'static str {
        let Some(p) = path else {
            return "//";
        };
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "py" | "pyw" | "pyi" | "toml" | "yaml" | "yml" | "sh" | "bash" | "zsh" | "ps1"
            | "psm1" | "rb" | "r" | "pl" | "env" | "ini" | "conf" => "#",
            "sql" | "lua" | "hs" | "lhs" => "--",
            "bat" | "cmd" => "REM",
            "html" | "htm" | "xml" | "svg" | "md" => "<!--",
            _ => "//",
        }
    }

    pub fn extra_lang(&self, path: Option<&Path>) -> Option<ExtraLang> {
        let ext = path?
            .extension()
            .and_then(|e| e.to_str())?
            .to_ascii_lowercase();
        match ext.as_str() {
            "toml" => Some(ExtraLang::Toml),
            "ps1" | "psm1" | "psd1" => Some(ExtraLang::PowerShell),
            "diff" | "patch" => Some(ExtraLang::Diff),
            "env" | "ini" | "cfg" | "conf" => Some(ExtraLang::Env),
            _ => None,
        }
    }

    pub fn find_syntax(&self, path: Option<&Path>) -> Option<(&SyntaxSet, &SyntaxReference)> {
        let path = path?;
        let set = self.syntax_set()?;
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let mapped = match ext.to_ascii_lowercase().as_str() {
                "ts" | "tsx" | "mts" | "cts" | "jsx" | "mjs" | "cjs" => "js",
                "jsonc" | "jsonl" => "json",
                "scss" | "sass" => "css",
                _ => ext,
            };
            if let Some(syn) = set.find_syntax_by_extension(mapped) {
                return Some((set, syn));
            }
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && let Some(syn) = set.find_syntax_by_extension(name)
        {
            return Some((set, syn));
        }
        None
    }
}

fn leak_or_static_name(name: &str) -> &'static str {
    match name {
        "Rust" => "Rust",
        "JavaScript" => "JavaScript",
        "Python" => "Python",
        "JSON" => "JSON",
        "HTML" => "HTML",
        "CSS" => "CSS",
        "Markdown" => "Markdown",
        "YAML" => "YAML",
        "XML" => "XML",
        "C" => "C",
        "C++" => "C++",
        "C#" => "C#",
        "Go" => "Go",
        "Java" => "Java",
        "Ruby" => "Ruby",
        "PHP" => "PHP",
        "Lua" => "Lua",
        "SQL" => "SQL",
        "Bourne Again Shell (bash)" => "Shell Script",
        "Makefile" => "Makefile",
        _ => "Code",
    }
}

pub struct HighlightCache {
    version: u64,
    theme_kind: VsThemeKind,
    path_key: String,
    using_full_syntect: bool,
    lines: HashMap<usize, Arc<[StyledSpan]>>,
    line_lru: VecDeque<usize>,
    /// Sparse `(ParseState, ScopeStack)` checkpoints every CHECKPOINT_STRIDE lines + chunk hashes.
    checkpoints: Vec<(ParseState, ScopeStack)>,
    chunk_hashes: Vec<u64>,
}

impl HighlightCache {
    pub fn new() -> Self {
        Self {
            version: 0,
            theme_kind: VsThemeKind::LiquidGlassDark,
            path_key: String::new(),
            using_full_syntect: false,
            lines: HashMap::new(),
            line_lru: VecDeque::new(),
            checkpoints: Vec::new(),
            chunk_hashes: Vec::new(),
        }
    }

    pub fn invalidate(&mut self) {
        self.version = 0;
        self.lines.clear();
        self.line_lru.clear();
        self.checkpoints.clear();
        self.chunk_hashes.clear();
    }

    pub fn trim_memory(&mut self) {
        while self.line_lru.len() > 64 {
            if let Some(old) = self.line_lru.pop_front() {
                self.lines.remove(&old);
            }
        }
        self.line_lru.shrink_to_fit();
        self.lines.shrink_to_fit();
        if self.checkpoints.len() > 16 {
            self.checkpoints.truncate(16);
            self.chunk_hashes.truncate(15);
        }
        self.checkpoints.shrink_to_fit();
        self.chunk_hashes.shrink_to_fit();
    }

    fn insert_line(&mut self, line_idx: usize, spans: Arc<[StyledSpan]>) -> Arc<[StyledSpan]> {
        if self.lines.len() >= MAX_CACHED_LINES
            && let Some(evict) = self.line_lru.pop_front()
        {
            self.lines.remove(&evict);
        }
        self.line_lru.push_back(line_idx);
        self.lines.insert(line_idx, Arc::clone(&spans));
        spans
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_line_spans(
        &mut self,
        engine: &SyntaxEngine,
        theme: &VsTheme,
        path: Option<&Path>,
        version: u64,
        line_idx: usize,
        line_count: usize,
        get_line: &dyn Fn(usize) -> String,
    ) -> Arc<[StyledSpan]> {
        let pkey = path
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let syntect_ready = engine.syntax_set().is_some();

        let full_reset = self.theme_kind != theme.kind
            || self.path_key != pkey
            || (syntect_ready && !self.using_full_syntect);
        if full_reset {
            self.version = version;
            self.theme_kind = theme.kind;
            self.path_key = pkey;
            self.using_full_syntect = syntect_ready;
            self.lines.clear();
            self.line_lru.clear();
            self.checkpoints.clear();
            self.chunk_hashes.clear();
        } else if self.version != version {
            self.version = version;
            // Preserve unchanged prefix checkpoints so typing near bottom doesn't re-parse file start!
            let mut valid_chunks = 0usize;
            for (cp_idx, &old_hash) in self.chunk_hashes.iter().enumerate() {
                let start = cp_idx * CHECKPOINT_STRIDE;
                if start >= line_count {
                    break;
                }
                let mut h = 0xcbf29ce484222325u64;
                for off in 0..CHECKPOINT_STRIDE {
                    if start + off >= line_count {
                        break;
                    }
                    fnv1a_step(&mut h, &get_line(start + off));
                }
                if h != old_hash {
                    break;
                }
                valid_chunks = cp_idx + 1;
            }
            let keep_lines_before = valid_chunks * CHECKPOINT_STRIDE;
            self.checkpoints.truncate(valid_chunks + 1);
            self.chunk_hashes.truncate(valid_chunks);
            self.lines.retain(|&l, _| l < keep_lines_before);
            self.line_lru.retain(|&l| l < keep_lines_before);
        }

        if let Some(cached) = self.lines.get(&line_idx) {
            return Arc::clone(cached);
        }

        if let Some(extra) = engine.extra_lang(path) {
            let line = get_line(line_idx);
            let spans: Arc<[StyledSpan]> = if line.len() > MAX_HIGHLIGHT_LINE_BYTES {
                Vec::new().into()
            } else {
                highlight_extra_line(extra, &line, theme).into()
            };
            return self.insert_line(line_idx, spans);
        }

        let Some((set, syntax)) = engine.find_syntax(path) else {
            let line = get_line(line_idx);
            let spans: Arc<[StyledSpan]> = if line.len() > MAX_HIGHLIGHT_LINE_BYTES {
                Vec::new().into()
            } else {
                fast_fallback_line(&line, path, theme).into()
            };
            return self.insert_line(line_idx, spans);
        };

        if self.checkpoints.is_empty() {
            self.checkpoints
                .push((ParseState::new(syntax), ScopeStack::new()));
        }

        let target_cp = line_idx / CHECKPOINT_STRIDE;
        let max_cp = target_cp.min(self.checkpoints.len() + MAX_CHUNKS_PER_FRAME);

        while self.checkpoints.len() <= max_cp + 1 {
            let cp_idx = self.checkpoints.len() - 1;
            let start_line = cp_idx * CHECKPOINT_STRIDE;
            if start_line >= line_count && line_count > 0 {
                break;
            }
            let (mut state, mut scope_stack) = self.checkpoints[cp_idx].clone();
            let cache_spans_in_chunk = cp_idx + 1 >= target_cp;
            let mut h = 0xcbf29ce484222325u64;

            for off in 0..CHECKPOINT_STRIDE {
                let l_idx = start_line + off;
                if l_idx >= line_count && l_idx > 0 {
                    break;
                }
                let mut line = get_line(l_idx);
                fnv1a_step(&mut h, &line);
                if line.len() > MAX_HIGHLIGHT_LINE_BYTES {
                    if cache_spans_in_chunk {
                        let _ = self.insert_line(l_idx, Arc::from([]));
                    }
                    continue;
                }
                line.push('\n');
                if let Ok(ops) = state.parse_line(&line, set) {
                    if cache_spans_in_chunk {
                        let spans: Arc<[StyledSpan]> =
                            ops_to_spans(&line, &ops, &mut scope_stack, theme, path).into();
                        let _ = self.insert_line(l_idx, spans);
                    } else {
                        for (_, op) in &ops {
                            let _ = scope_stack.apply(op);
                        }
                    }
                }
            }
            self.checkpoints.push((state, scope_stack));
            self.chunk_hashes.push(h);
            if let Some(found) = self.lines.get(&line_idx) {
                return Arc::clone(found);
            }
        }

        let cp_idx = (line_idx / CHECKPOINT_STRIDE).min(self.checkpoints.len() - 1);
        let start_line = cp_idx * CHECKPOINT_STRIDE;
        let (mut state, mut scope_stack) = self.checkpoints[cp_idx].clone();

        for l_idx in start_line..=line_idx {
            let mut line = get_line(l_idx);
            if line.len() > MAX_HIGHLIGHT_LINE_BYTES {
                let _ = self.insert_line(l_idx, Arc::from([]));
                continue;
            }
            line.push('\n');
            if let Ok(ops) = state.parse_line(&line, set) {
                let spans: Arc<[StyledSpan]> =
                    ops_to_spans(&line, &ops, &mut scope_stack, theme, path).into();
                let _ = self.insert_line(l_idx, spans);
            }
        }

        self.lines
            .get(&line_idx)
            .map(Arc::clone)
            .unwrap_or_else(|| Arc::from([]))
    }
}

impl Default for HighlightCache {
    fn default() -> Self {
        Self::new()
    }
}

fn ops_to_spans(
    line_with_nl: &str,
    ops: &[(usize, syntect::parsing::ScopeStackOp)],
    stack: &mut ScopeStack,
    theme: &VsTheme,
    path: Option<&Path>,
) -> Vec<StyledSpan> {
    let text_len = line_with_nl.trim_end_matches('\n').len();
    let ext = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_ts = matches!(ext.as_str(), "ts" | "tsx" | "mts" | "cts");
    let is_cpp = matches!(
        ext.as_str(),
        "c" | "h" | "hpp" | "hh" | "hxx" | "h++" | "cpp" | "cc" | "cxx" | "c++"
    );

    let mut spans = Vec::new();
    let mut cur_byte = 0usize;

    for (offset, op) in ops {
        let off = (*offset).min(text_len);
        if off > cur_byte {
            let (color, italic, bold) = color_for_scope(stack, theme);
            let slice = &line_with_nl[cur_byte..off];
            if is_ts && color == theme.editor_fg {
                push_ts_refined_spans(cur_byte, slice, theme, &mut spans);
            } else if is_cpp && color == theme.editor_fg {
                push_cpp_refined_spans(cur_byte, slice, theme, &mut spans);
            } else {
                spans.push(StyledSpan {
                    start_byte: cur_byte,
                    end_byte: off,
                    color,
                    italic,
                    bold,
                });
            }
            cur_byte = off;
        }
        let _ = stack.apply(op);
    }

    if cur_byte < text_len {
        let (color, italic, bold) = color_for_scope(stack, theme);
        let slice = &line_with_nl[cur_byte..text_len];
        if is_ts && color == theme.editor_fg {
            push_ts_refined_spans(cur_byte, slice, theme, &mut spans);
        } else if is_cpp && color == theme.editor_fg {
            push_cpp_refined_spans(cur_byte, slice, theme, &mut spans);
        } else {
            spans.push(StyledSpan {
                start_byte: cur_byte,
                end_byte: text_len,
                color,
                italic,
                bold,
            });
        }
    }
    spans
}

fn push_cpp_refined_spans(base: usize, slice: &str, theme: &VsTheme, out: &mut Vec<StyledSpan>) {
    let mut idx = 0usize;
    let bytes = slice.as_bytes();
    while idx < slice.len() {
        let Some(ch) = slice[idx..].chars().next() else {
            break;
        };
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = idx;
            while idx < bytes.len() && (bytes[idx].is_ascii_alphanumeric() || bytes[idx] == b'_') {
                idx += 1;
            }
            let word = &slice[start..idx];
            let color = match word {
                "constexpr" | "consteval" | "constinit" | "nullptr" | "concept" | "requires"
                | "co_await" | "co_yield" | "co_return" | "noexcept" | "decltype"
                | "static_assert" | "override" | "final" | "using" | "namespace" => {
                    theme.syn_keyword
                }
                "std" | "vector" | "string" | "string_view" | "array" | "map" | "unordered_map"
                | "set" | "unordered_set" | "pair" | "tuple" | "optional" | "variant"
                | "unique_ptr" | "shared_ptr" | "span" | "size_t" | "int64_t" | "uint64_t"
                | "int32_t" | "uint32_t" => theme.syn_type,
                "cout" | "cin" | "cerr" | "endl" | "sort" | "printf" | "scanf" => {
                    theme.syn_function
                }
                _ => theme.editor_fg,
            };
            out.push(StyledSpan {
                start_byte: base + start,
                end_byte: base + idx,
                color,
                italic: false,
                bold: false,
            });
        } else {
            let next = idx + ch.len_utf8();
            out.push(StyledSpan {
                start_byte: base + idx,
                end_byte: base + next,
                color: theme.editor_fg,
                italic: false,
                bold: false,
            });
            idx = next;
        }
    }
}

fn push_ts_refined_spans(base: usize, slice: &str, theme: &VsTheme, out: &mut Vec<StyledSpan>) {
    let mut idx = 0usize;
    let bytes = slice.as_bytes();
    while idx < slice.len() {
        let Some(ch) = slice[idx..].chars().next() else {
            break;
        };
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = idx;
            while idx < bytes.len() && (bytes[idx].is_ascii_alphanumeric() || bytes[idx] == b'_') {
                idx += 1;
            }
            let word = &slice[start..idx];
            let color = match word {
                "interface" | "type" | "enum" | "implements" | "namespace" | "declare"
                | "abstract" | "readonly" | "private" | "protected" | "public" | "override" => {
                    theme.syn_keyword
                }
                "as" | "is" | "keyof" | "infer" | "satisfies" => theme.syn_control,
                "string" | "number" | "boolean" | "unknown" | "never" | "any" | "void"
                | "object" => theme.syn_type,
                _ if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) => theme.syn_type,
                _ => theme.editor_fg,
            };
            out.push(StyledSpan {
                start_byte: base + start,
                end_byte: base + idx,
                color,
                italic: false,
                bold: false,
            });
        } else {
            let next = idx + ch.len_utf8();
            out.push(StyledSpan {
                start_byte: base + idx,
                end_byte: base + next,
                color: theme.editor_fg,
                italic: false,
                bold: false,
            });
            idx = next;
        }
    }
}

/// Instant lightweight fallback tokenizer used only during the first ~20ms before
/// background TextMate grammar decompression completes, or for plain config files.
fn fast_fallback_line(line: &str, path: Option<&Path>, theme: &VsTheme) -> Vec<StyledSpan> {
    let ext = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_code = matches!(
        ext.as_str(),
        "rs" | "c"
            | "h"
            | "hpp"
            | "cpp"
            | "cc"
            | "cxx"
            | "py"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "go"
            | "java"
            | "cs"
    );
    if !is_code {
        return Vec::new();
    }

    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || (ext == "py" && trimmed.starts_with('#')) {
        return vec![StyledSpan {
            start_byte: 0,
            end_byte: line.len(),
            color: theme.syn_comment,
            italic: false,
            bold: false,
        }];
    }
    if trimmed.starts_with('#') {
        return vec![StyledSpan {
            start_byte: 0,
            end_byte: line.len(),
            color: theme.syn_control,
            italic: false,
            bold: false,
        }];
    }

    let mut spans = Vec::new();
    let mut i = 0usize;
    let bytes = line.as_bytes();
    while i < line.len() {
        let Some(ch) = line[i..].chars().next() else {
            break;
        };
        if ch == '"' || ch == '\'' {
            let start = i;
            i += 1;
            let mut esc = false;
            while i < line.len() {
                let Some(c) = line[i..].chars().next() else {
                    break;
                };
                i += c.len_utf8();
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == ch {
                    break;
                }
            }
            spans.push(StyledSpan {
                start_byte: start,
                end_byte: i,
                color: theme.syn_string,
                italic: false,
                bold: false,
            });
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let col = match word {
                "if" | "else" | "for" | "while" | "return" | "match" | "switch" | "break"
                | "continue" | "try" | "catch" | "import" | "export" => theme.syn_control,
                "fn" | "let" | "mut" | "pub" | "struct" | "enum" | "impl" | "use" | "mod"
                | "int" | "long" | "double" | "float" | "bool" | "char" | "void" | "auto"
                | "class" | "const" | "constexpr" | "namespace" | "using" | "template"
                | "typename" | "true" | "false" | "nullptr" | "def" | "function" => {
                    theme.syn_keyword
                }
                _ if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) => theme.syn_type,
                _ => theme.editor_fg,
            };
            spans.push(StyledSpan {
                start_byte: start,
                end_byte: i,
                color: col,
                italic: false,
                bold: false,
            });
        } else if ch.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.') {
                i += 1;
            }
            spans.push(StyledSpan {
                start_byte: start,
                end_byte: i,
                color: theme.syn_number,
                italic: false,
                bold: false,
            });
        } else {
            let next = i + ch.len_utf8();
            spans.push(StyledSpan {
                start_byte: i,
                end_byte: next,
                color: theme.editor_fg,
                italic: false,
                bold: false,
            });
            i = next;
        }
    }
    spans
}

static SCOPE_RULES: OnceLock<Vec<(ScopeSelectors, u8)>> = OnceLock::new();

fn scope_rules_compiled() -> &'static Vec<(ScopeSelectors, u8)> {
    SCOPE_RULES.get_or_init(|| {
        let defs = [
            ("comment", 0u8),
            ("string.regexp", 1),
            ("constant.character.escape", 1),
            ("string", 2),
            ("constant.numeric", 3),
            ("constant.language", 4),
            ("constant", 5),
            ("keyword.control", 6),
            ("keyword.operator", 7),
            ("keyword", 4),
            ("storage.type", 4),
            ("storage", 4),
            ("entity.name.function", 8),
            ("support.function", 8),
            ("entity.name.type", 9),
            ("entity.name.struct", 9),
            ("entity.name.enum", 9),
            ("entity.name.trait", 9),
            ("entity.name.class", 9),
            ("support.type", 9),
            ("support.class", 9),
            ("entity.name.tag", 10),
            ("entity.other.attribute-name", 11),
            ("support.type.property-name", 12),
            ("meta.object-literal.key", 12),
            ("variable.parameter", 11),
            ("variable.language", 4),
            ("variable", 11),
            ("markup.heading", 13),
            ("markup.bold", 14),
            ("markup.italic", 15),
            ("markup.inline.raw", 2),
            ("invalid", 16),
        ];
        defs.into_iter()
            .filter_map(|(s, tag)| s.parse::<ScopeSelectors>().ok().map(|sel| (sel, tag)))
            .collect()
    })
}

fn color_for_scope(stack: &ScopeStack, theme: &VsTheme) -> (Color32, bool, bool) {
    let scopes = stack.as_slice();
    let mut best_score = 0.0f64;
    let mut best_tag = 255u8;

    for (sel, tag) in scope_rules_compiled() {
        if let Some(score) = sel.does_match(scopes) {
            let val = score.0;
            if val > best_score {
                best_score = val;
                best_tag = *tag;
            }
        }
    }

    match best_tag {
        0 => (theme.syn_comment, false, false),
        1 => (theme.syn_escape, false, false),
        2 => (theme.syn_string, false, false),
        3 => (theme.syn_number, false, false),
        4 => (theme.syn_keyword, false, false),
        5 => (theme.syn_constant, false, false),
        6 => (theme.syn_control, false, false),
        7 => (theme.syn_operator, false, false),
        8 => (theme.syn_function, false, false),
        9 => (theme.syn_type, false, false),
        10 => (theme.syn_tag, false, false),
        11 => (theme.syn_variable, false, false),
        12 => (theme.syn_property, false, false),
        13 => (theme.syn_keyword, false, true),
        14 => (theme.editor_fg, false, true),
        15 => (theme.syn_control, false, false),
        16 => (theme.error_fg, false, false),
        _ => (theme.editor_fg, false, false),
    }
}

fn highlight_extra_line(lang: ExtraLang, line: &str, theme: &VsTheme) -> Vec<StyledSpan> {
    match lang {
        ExtraLang::Diff => {
            let color = if line.starts_with("+++")
                || line.starts_with("---")
                || line.starts_with("diff ")
            {
                theme.syn_keyword
            } else if line.starts_with("@@") {
                theme.syn_control
            } else if line.starts_with('+') {
                theme.git_added
            } else if line.starts_with('-') {
                theme.git_deleted
            } else {
                theme.editor_fg
            };
            vec![StyledSpan {
                start_byte: 0,
                end_byte: line.len(),
                color,
                italic: false,
                bold: line.starts_with("@@"),
            }]
        }
        ExtraLang::Toml | ExtraLang::Env => highlight_toml_or_env(line, theme),
        ExtraLang::PowerShell => highlight_powershell(line, theme),
    }
}

fn highlight_toml_or_env(line: &str, theme: &VsTheme) -> Vec<StyledSpan> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return vec![StyledSpan {
            start_byte: 0,
            end_byte: line.len(),
            color: theme.syn_comment,
            italic: false,
            bold: false,
        }];
    }
    if trimmed.starts_with('[') {
        return vec![StyledSpan {
            start_byte: 0,
            end_byte: line.len(),
            color: theme.syn_type,
            italic: false,
            bold: true,
        }];
    }
    let mut spans = Vec::new();
    if let Some(eq_idx) = line.find('=') {
        spans.push(StyledSpan {
            start_byte: 0,
            end_byte: eq_idx,
            color: theme.syn_property,
            italic: false,
            bold: false,
        });
        spans.push(StyledSpan {
            start_byte: eq_idx,
            end_byte: eq_idx + 1,
            color: theme.syn_operator,
            italic: false,
            bold: false,
        });
        let rest = &line[eq_idx + 1..];
        let base = eq_idx + 1;
        let mut i = 0usize;
        while i < rest.len() {
            let Some(ch) = rest[i..].chars().next() else {
                break;
            };
            if ch == '"' || ch == '\'' {
                let q = ch;
                let start = i;
                i += 1;
                let mut esc = false;
                while i < rest.len() {
                    let Some(c) = rest[i..].chars().next() else {
                        break;
                    };
                    i += c.len_utf8();
                    if esc {
                        esc = false;
                    } else if c == '\\' && q == '"' {
                        esc = true;
                    } else if c == q {
                        break;
                    }
                }
                spans.push(StyledSpan {
                    start_byte: base + start,
                    end_byte: base + i,
                    color: theme.syn_string,
                    italic: false,
                    bold: false,
                });
            } else if ch == '#' {
                spans.push(StyledSpan {
                    start_byte: base + i,
                    end_byte: line.len(),
                    color: theme.syn_comment,
                    italic: false,
                    bold: false,
                });
                break;
            } else if ch.is_ascii_digit() {
                let start = i;
                while i < rest.len()
                    && (rest.as_bytes()[i].is_ascii_digit()
                        || rest.as_bytes()[i] == b'.'
                        || rest.as_bytes()[i] == b'_')
                {
                    i += 1;
                }
                spans.push(StyledSpan {
                    start_byte: base + start,
                    end_byte: base + i,
                    color: theme.syn_number,
                    italic: false,
                    bold: false,
                });
            } else if rest[i..].starts_with("true") || rest[i..].starts_with("false") {
                let len = if rest[i..].starts_with("true") { 4 } else { 5 };
                spans.push(StyledSpan {
                    start_byte: base + i,
                    end_byte: base + i + len,
                    color: theme.syn_keyword,
                    italic: false,
                    bold: false,
                });
                i += len;
            } else {
                let next = i + ch.len_utf8();
                spans.push(StyledSpan {
                    start_byte: base + i,
                    end_byte: base + next,
                    color: theme.editor_fg,
                    italic: false,
                    bold: false,
                });
                i = next;
            }
        }
        return spans;
    }
    vec![StyledSpan {
        start_byte: 0,
        end_byte: line.len(),
        color: theme.editor_fg,
        italic: false,
        bold: false,
    }]
}

fn highlight_powershell(line: &str, theme: &VsTheme) -> Vec<StyledSpan> {
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < line.len() {
        let Some(ch) = line[i..].chars().next() else {
            break;
        };
        if ch == '#' {
            spans.push(StyledSpan {
                start_byte: i,
                end_byte: line.len(),
                color: theme.syn_comment,
                italic: false,
                bold: false,
            });
            break;
        } else if ch == '$' {
            let start = i;
            i += 1;
            while i < line.len()
                && (line.as_bytes()[i].is_ascii_alphanumeric()
                    || line.as_bytes()[i] == b'_'
                    || line.as_bytes()[i] == b':')
            {
                i += 1;
            }
            spans.push(StyledSpan {
                start_byte: start,
                end_byte: i,
                color: theme.syn_variable,
                italic: false,
                bold: false,
            });
        } else if ch == '"' || ch == '\'' {
            let q = ch;
            let start = i;
            i += 1;
            while i < line.len() {
                let Some(c) = line[i..].chars().next() else {
                    break;
                };
                i += c.len_utf8();
                if c == q {
                    break;
                }
            }
            spans.push(StyledSpan {
                start_byte: start,
                end_byte: i,
                color: theme.syn_string,
                italic: false,
                bold: false,
            });
        } else if ch.is_ascii_alphabetic() {
            let start = i;
            while i < line.len()
                && (line.as_bytes()[i].is_ascii_alphanumeric() || line.as_bytes()[i] == b'-')
            {
                i += 1;
            }
            let word = &line[start..i];
            let lower = word.to_ascii_lowercase();
            let col = match lower.as_str() {
                "if" | "else" | "elseif" | "foreach" | "for" | "while" | "switch" | "return"
                | "break" | "continue" | "try" | "catch" | "finally" | "throw" => theme.syn_control,
                "function" | "param" | "begin" | "process" | "end" | "filter" | "class" => {
                    theme.syn_keyword
                }
                _ if word.contains('-') => theme.syn_function,
                _ => theme.editor_fg,
            };
            spans.push(StyledSpan {
                start_byte: start,
                end_byte: i,
                color: col,
                italic: false,
                bold: false,
            });
        } else {
            let next = i + ch.len_utf8();
            spans.push(StyledSpan {
                start_byte: i,
                end_byte: next,
                color: theme.editor_fg,
                italic: false,
                bold: false,
            });
            i = next;
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_engine_highlights_rust_and_toml() {
        let mut engine = SyntaxEngine::new();
        engine.ensure_loaded_for_test();
        let theme = VsTheme::liquid_glass_dark();
        let mut cache = HighlightCache::new();
        let rs_line = "fn main() { let x = 42; }";
        let spans = cache.get_line_spans(
            &engine,
            &theme,
            Some(Path::new("main.rs")),
            1,
            0,
            1,
            &|_| rs_line.to_string(),
        );
        assert!(!spans.is_empty());

        // Multiline comment crossing CHECKPOINT_STRIDE (line 32+) preserves ScopeStack
        let mut ml = vec!["/* start".to_string()];
        for i in 1..40 {
            ml.push(format!("still inside comment {i}"));
        }
        ml.push("*/".to_string());
        let line36 = cache.get_line_spans(
            &engine,
            &theme,
            Some(Path::new("a.cpp")),
            2,
            36,
            ml.len(),
            &|i| ml.get(i).cloned().unwrap_or_default(),
        );
        assert!(!line36.is_empty());
        assert_eq!(line36[0].color, theme.syn_comment);

        let toml_line = "name = \"cowcode\"";
        let t_spans = cache.get_line_spans(
            &engine,
            &theme,
            Some(Path::new("Cargo.toml")),
            1,
            0,
            1,
            &|_| toml_line.to_string(),
        );
        assert!(t_spans.len() >= 3);
        assert_eq!(engine.language_name(Some(Path::new("solve.cpp"))), "C++");
    }
}
