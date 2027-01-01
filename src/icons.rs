use egui::Color32;
use std::path::Path;

/// Embedded open-source fonts (`@vscode/codicons`, decoded `seti-ui`, `JetBrains Mono NL`, `Inter`).
pub const CODICON_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/codicon.ttf");
pub const SETI_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/seti.ttf");
pub const JETBRAINS_MONO_BYTES: &[u8] =
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf");
pub const INTER_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");

pub const FONT_CODICON: &str = "codicon";
pub const FONT_SETI: &str = "seti";
pub const FONT_MONO_JETBRAINS: &str = "jetbrains_mono";
pub const FONT_MONO_CONSOLAS: &str = "consolas";
pub const FONT_UI_INTER: &str = "inter_ui";

/// Exact Unicode codepoints from `@vscode/codicons` (`codicon.ttf`).
#[allow(dead_code)]
pub mod codicon {
    pub const LIGHTBULB: char = '\u{EA61}';
    pub const REPO: char = '\u{EA62}';
    pub const SOURCE_CONTROL: char = '\u{EA68}';
    pub const COMMENT: char = '\u{EA6B}';
    pub const WARNING: char = '\u{EA6C}';
    pub const SEARCH: char = '\u{EA6D}';
    pub const EYE: char = '\u{EA70}';
    pub const CIRCLE_FILLED: char = '\u{EA71}';
    pub const EDIT: char = '\u{EA73}';
    pub const INFO: char = '\u{EA74}';
    pub const LOCK: char = '\u{EA75}';
    pub const CLOSE: char = '\u{EA76}';
    pub const SYNC: char = '\u{EA77}';
    pub const FILE: char = '\u{EA7B}';
    pub const MORE: char = '\u{EA7C}';
    pub const NEW_FILE: char = '\u{EA7F}';
    pub const NEW_FOLDER: char = '\u{EA80}';
    pub const TRASH: char = '\u{EA81}';
    pub const HISTORY: char = '\u{EA82}';
    pub const FOLDER: char = '\u{EA83}';
    pub const TERMINAL: char = '\u{EA85}';
    pub const ERROR: char = '\u{EA87}';
    pub const SYMBOL_VARIABLE: char = '\u{EA88}';
    pub const SYMBOL_MODULE: char = '\u{EA8B}';
    pub const SYMBOL_FUNCTION: char = '\u{EA8C}';
    pub const SYMBOL_STRUCT: char = '\u{EA91}';
    pub const SYMBOL_KEY: char = '\u{EA93}';
    pub const SYMBOL_ENUM: char = '\u{EA95}';
    pub const ARROW_DOWN: char = '\u{EA9A}';
    pub const ARROW_LEFT: char = '\u{EA9B}';
    pub const ARROW_RIGHT: char = '\u{EA9C}';
    pub const ARROW_UP: char = '\u{EAA1}';
    pub const BELL: char = '\u{EAA2}';
    pub const BUG: char = '\u{EAAF}';
    pub const CASE_SENSITIVE: char = '\u{EAB1}';
    pub const CHECK: char = '\u{EAB2}';
    pub const CHEVRON_DOWN: char = '\u{EAB4}';
    pub const CHEVRON_LEFT: char = '\u{EAB5}';
    pub const CHEVRON_RIGHT: char = '\u{EAB6}';
    pub const CHEVRON_UP: char = '\u{EAB7}';
    pub const CHROME_CLOSE: char = '\u{EAB8}';
    pub const CHROME_MAXIMIZE: char = '\u{EAB9}';
    pub const CHROME_MINIMIZE: char = '\u{EABA}';
    pub const CHROME_RESTORE: char = '\u{EABB}';
    pub const CLEAR_ALL: char = '\u{EABF}';
    pub const CLOSE_ALL: char = '\u{EAC1}';
    pub const CODE: char = '\u{EAC4}';
    pub const COLLAPSE_ALL: char = '\u{EAC5}';
    pub const COLOR_MODE: char = '\u{EAC6}';
    pub const DEBUG_ALT: char = '\u{EB91}';
    pub const DEBUG_RESTART: char = '\u{EAD2}';
    pub const DEBUG_START: char = '\u{EAD3}';
    pub const DEBUG_STOP: char = '\u{EAD7}';
    pub const DEBUG: char = '\u{EAD8}';
    pub const DIFF_ADDED: char = '\u{EADC}';
    pub const DIFF_MODIFIED: char = '\u{EADE}';
    pub const DIFF_REMOVED: char = '\u{EADF}';
    pub const DIFF: char = '\u{EAE1}';
    pub const DISCARD: char = '\u{EAE2}';
    pub const EMPTY_WINDOW: char = '\u{EAE4}';
    pub const EXTENSIONS: char = '\u{EAE6}';
    pub const FILE_CODE: char = '\u{EAE9}';
    pub const FILES: char = '\u{EAF0}';
    pub const FILTER: char = '\u{EAF1}';
    pub const FOLDER_OPENED: char = '\u{EAF7}';
    pub const GEAR: char = '\u{EAF8}';
    pub const GIT_COMMIT: char = '\u{EAFC}';
    pub const COMPARE_CHANGES: char = '\u{EAFD}';
    pub const GO_TO_FILE: char = '\u{EA94}';
    pub const HOME: char = '\u{EB06}';
    pub const JSON: char = '\u{EB0F}';
    pub const LIST_TREE: char = '\u{EB86}';
    pub const PIN: char = '\u{EB2B}';
    pub const PLAY: char = '\u{EB2C}';
    pub const PLUS: char = '\u{EA60}';
    pub const PRESERVE_CASE: char = '\u{EB2E}';
    pub const REFRESH: char = '\u{EB37}';
    pub const REGEX: char = '\u{EB38}';
    pub const REMOTE: char = '\u{EB3A}';
    pub const REMOVE: char = '\u{EB3B}';
    pub const REPLACE_ALL: char = '\u{EB3C}';
    pub const REPLACE: char = '\u{EB3D}';
    pub const REPO_SYNC: char = '\u{EA77}';
    pub const ROCKET: char = '\u{EB44}';
    pub const SAVE_ALL: char = '\u{EB49}';
    pub const SAVE: char = '\u{EB4B}';
    pub const SCREEN_FULL: char = '\u{EB4C}';
    pub const SCREEN_NORMAL: char = '\u{EB4D}';
    pub const SETTINGS_GEAR: char = '\u{EB51}';
    pub const SETTINGS: char = '\u{EB52}';
    pub const SPARKLE: char = '\u{EB55}';
    pub const SPLIT_HORIZONTAL: char = '\u{EB56}';
    pub const SPLIT_VERTICAL: char = '\u{EB57}';
    pub const SYMBOL_CLASS: char = '\u{EB5B}';
    pub const SYMBOL_KEYWORD: char = '\u{EB62}';
    pub const SYMBOL_SNIPPET: char = '\u{EB66}';
    pub const TERMINAL_CMD: char = '\u{EBC4}';
    pub const TERMINAL_POWERSHELL: char = '\u{EBC7}';
    pub const TOOLS: char = '\u{EB6D}';
    pub const WHITESPACE: char = '\u{EB7D}';
    pub const WHOLE_WORD: char = '\u{EB7E}';
    pub const WORD_WRAP: char = '\u{EB80}';
    pub const EXPAND_ALL: char = '\u{EB95}';
    pub const ACCOUNT: char = '\u{EB99}';
    pub const BELL_DOT: char = '\u{EB9A}';
    pub const BELL_SLASH: char = '\u{EC08}';
    pub const DEBUG_CONSOLE: char = '\u{EB9B}';
    pub const OUTPUT: char = '\u{EB9D}';
    pub const RUN_ALL: char = '\u{EB9E}';
    pub const PINNED: char = '\u{EBA0}';
    pub const PASS: char = '\u{EBA4}';
    pub const COPY: char = '\u{EBCC}';
    pub const LAYOUT_PANEL: char = '\u{EBF2}';
    pub const LAYOUT_SIDEBAR_LEFT: char = '\u{EBF3}';
    pub const LAYOUT_SIDEBAR_RIGHT: char = '\u{EBF4}';
    pub const LAYOUT_STATUSBAR: char = '\u{EBF5}';
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIcon {
    pub glyph: char,
    pub font: &'static str,
    pub color: Color32,
}

#[inline]
const fn seti(glyph: char, r: u8, g: u8, b: u8) -> FileIcon {
    FileIcon {
        glyph,
        font: FONT_SETI,
        color: Color32::from_rgb(r, g, b),
    }
}

/// Resolve the Seti file icon and color for any path.
pub fn file_icon(path: &Path, is_light: bool) -> FileIcon {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match name.as_str() {
        "cargo.toml" => return seti('\u{E082}', 0xE3, 0x79, 0x33),
        "cargo.lock" => return seti('\u{E05D}', 0x8D, 0xC1, 0x49),
        "package.json" | "package-lock.json" => return seti('\u{E067}', 0xCC, 0x3E, 0x44),
        "tsconfig.json" | "jsconfig.json" => return seti('\u{E097}', 0x51, 0x9A, 0xBA),
        "dockerfile" | "containerfile" => return seti('\u{E025}', 0x51, 0x9A, 0xBA),
        "docker-compose.yml" | "docker-compose.yaml" => return seti('\u{E025}', 0xF5, 0x53, 0x85),
        "cmakelists.txt" | "makefile" | "gnumakefile" => return seti('\u{E05F}', 0x51, 0x9A, 0xBA),
        "readme" | "readme.md" | "readme.txt" => return seti('\u{E04D}', 0x51, 0x9A, 0xBA),
        "changelog" | "changelog.md" | "changelog.txt" | "changes.md" => {
            return seti('\u{E012}', 0x51, 0x9A, 0xBA);
        }
        "license" | "licence" | "license.md" | "license.txt" | "licence.md" | "licence.txt"
        | "copying" => return seti('\u{E05A}', 0xCB, 0xCB, 0x41),
        "contributing.md" | "contributing" => return seti('\u{E05A}', 0xCC, 0x3E, 0x44),
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitconfig" | ".gitkeep" => {
            return seti('\u{E034}', 0x6D, 0x80, 0x86);
        }
        ".env" | ".env.local" | ".env.example" => return seti('\u{E019}', 0x6D, 0x80, 0x86),
        "yarn.lock" => return seti('\u{E0A6}', 0x51, 0x9A, 0xBA),
        "pom.xml" | "mvnw" => return seti('\u{E061}', 0xCC, 0x3E, 0x44),
        _ => {}
    }

    if name.starts_with("vite.config.") {
        return seti('\u{E09C}', 0xCB, 0xCB, 0x41);
    }
    if name.starts_with("webpack.") {
        return seti('\u{E0A0}', 0x51, 0x9A, 0xBA);
    }
    if name.ends_with(".test.ts") || name.ends_with(".spec.ts") {
        return seti('\u{E099}', 0xE3, 0x79, 0x33);
    }
    if name.ends_with(".test.js") || name.ends_with(".spec.js") {
        return seti('\u{E051}', 0xE3, 0x79, 0x33);
    }
    if name.ends_with(".test.tsx")
        || name.ends_with(".spec.tsx")
        || name.ends_with(".test.jsx")
        || name.ends_with(".spec.jsx")
    {
        return seti('\u{E07D}', 0xE3, 0x79, 0x33);
    }
    if name.ends_with(".d.ts") {
        return seti('\u{E099}', 0x51, 0x9A, 0xBA);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "rs" => seti('\u{E082}', 0xDE, 0x93, 0x5F),
        "ts" | "mts" | "cts" => seti('\u{E099}', 0x51, 0x9A, 0xBA),
        "tsx" | "jsx" => seti('\u{E07D}', 0x51, 0x9A, 0xBA),
        "js" | "mjs" | "cjs" => seti('\u{E051}', 0xCB, 0xCB, 0x41),
        "py" | "pyw" | "pyi" => seti('\u{E07B}', 0x51, 0x9A, 0xBA),
        "ipynb" => seti('\u{E066}', 0x51, 0x9A, 0xBA),
        "go" => seti('\u{E03A}', 0x51, 0x9A, 0xBA),
        "c" => seti('\u{E00C}', 0x51, 0x9A, 0xBA),
        "h" => seti('\u{E00C}', 0xA0, 0x74, 0xC4),
        "cpp" | "cc" | "cxx" | "c++" => seti('\u{E01A}', 0x51, 0x9A, 0xBA),
        "hpp" | "hh" | "hxx" | "h++" => seti('\u{E01A}', 0xA0, 0x74, 0xC4),
        "cs" => seti('\u{E00B}', 0x51, 0x9A, 0xBA),
        "fs" | "fsx" | "fsi" => seti('\u{E02E}', 0x51, 0x9A, 0xBA),
        "java" => seti('\u{E050}', 0xCC, 0x3E, 0x44),
        "kt" | "kts" => seti('\u{E058}', 0xE3, 0x79, 0x33),
        "rb" => seti('\u{E081}', 0xCC, 0x3E, 0x44),
        "php" => seti('\u{E070}', 0xA0, 0x74, 0xC4),
        "lua" => seti('\u{E05E}', 0x51, 0x9A, 0xBA),
        "swift" => seti('\u{E092}', 0xE3, 0x79, 0x33),
        "dart" => seti('\u{E021}', 0x51, 0x9A, 0xBA),
        "zig" => seti('\u{E0A8}', 0xE3, 0x79, 0x33),
        "r" | "rmd" => seti('\u{E001}', 0x51, 0x9A, 0xBA),
        "vue" => seti('\u{E09D}', 0x8D, 0xC1, 0x49),
        "svelte" => seti('\u{E090}', 0xCC, 0x3E, 0x44),
        "html" | "htm" | "xhtml" => seti('\u{E048}', 0xE3, 0x79, 0x33),
        "css" => seti('\u{E01D}', 0x51, 0x9A, 0xBA),
        "scss" | "sass" => seti('\u{E084}', 0xF5, 0x53, 0x85),
        "less" => seti('\u{E059}', 0x51, 0x9A, 0xBA),
        "json" | "jsonc" | "jsonl" | "cson" => seti('\u{E055}', 0xCB, 0xCB, 0x41),
        "toml" | "ini" | "cfg" | "conf" | "config" | "env" => seti('\u{E019}', 0x6D, 0x80, 0x86),
        "yaml" | "yml" => seti('\u{E0A7}', 0xA0, 0x74, 0xC4),
        "xml" | "xaml" | "csproj" | "plist" => seti('\u{E0A5}', 0xE3, 0x79, 0x33),
        "md" | "markdown" | "mdx" => seti('\u{E060}', 0x51, 0x9A, 0xBA),
        "sql" | "sqlite" | "db" => seti('\u{E022}', 0xF5, 0x53, 0x85),
        "sh" | "bash" | "zsh" | "fish" => seti('\u{E089}', 0x8D, 0xC1, 0x49),
        "ps1" | "psm1" | "psd1" => seti('\u{E074}', 0x51, 0x9A, 0xBA),
        "bat" | "cmd" => seti('\u{E0A2}', 0x51, 0x9A, 0xBA),
        "svg" => seti('\u{E091}', 0xA0, 0x74, 0xC4),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" => {
            seti('\u{E04C}', 0xA0, 0x74, 0xC4)
        }
        "ico" => seti('\u{E02F}', 0xCB, 0xCB, 0x41),
        "pdf" => seti('\u{E06D}', 0xCC, 0x3E, 0x44),
        "zip" | "tar" | "gz" | "7z" | "rar" | "jar" | "exe" | "dll" => {
            seti('\u{E0A9}', 0x6D, 0x80, 0x86)
        }
        "ttf" | "otf" | "woff" | "woff2" | "eot" => seti('\u{E033}', 0xCC, 0x3E, 0x44),
        "lock" | "key" | "pem" | "crt" => seti('\u{E05D}', 0x8D, 0xC1, 0x49),
        "wasm" => seti('\u{E09E}', 0xA0, 0x74, 0xC4),
        "graphql" | "gql" => seti('\u{E03E}', 0xF5, 0x53, 0x85),
        "hs" | "lhs" => seti('\u{E044}', 0xA0, 0x74, 0xC4),
        "ex" | "exs" => seti('\u{E028}', 0xA0, 0x74, 0xC4),
        "scala" => seti('\u{E086}', 0xCC, 0x3E, 0x44),
        "asm" | "s" => seti('\u{E004}', 0xCC, 0x3E, 0x44),
        "txt" | "log" => seti('\u{E023}', 0xB0, 0xB4, 0xB8),
        _ => {
            if is_light {
                seti('\u{E023}', 0x61, 0x61, 0x61)
            } else {
                seti('\u{E023}', 0xD4, 0xD7, 0xD6)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seti_icons_resolve_known_extensions() {
        let rs = file_icon(Path::new("src/main.rs"), false);
        assert_eq!(rs.glyph, '\u{E082}');
        let cpp = file_icon(Path::new("solve.cpp"), false);
        assert_eq!(cpp.glyph, '\u{E01A}');
        let ts = file_icon(Path::new("index.ts"), false);
        assert_eq!(ts.glyph, '\u{E099}');
    }
}
