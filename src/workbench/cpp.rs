use crate::editor::{DiagnosticItem, DiagnosticSeverity};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Instant;

static BUILD_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CppStandard {
    Cpp17,
    #[default]
    Cpp20,
    Cpp23,
}

#[allow(dead_code)]
impl CppStandard {
    pub const ALL: [Self; 3] = [Self::Cpp17, Self::Cpp20, Self::Cpp23];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpp17 => "C++17",
            Self::Cpp20 => "C++20",
            Self::Cpp23 => "C++23",
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            Self::Cpp17 => "-std=c++17",
            Self::Cpp20 => "-std=c++20",
            Self::Cpp23 => "-std=c++23",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CppOptLevel {
    Debug,
    #[default]
    FastO2,
}

#[allow(dead_code)]
impl CppOptLevel {
    pub const ALL: [Self; 2] = [Self::Debug, Self::FastO2];

    pub fn label(self) -> &'static str {
        match self {
            Self::Debug => "Debug (-O0 -g)",
            Self::FastO2 => "Fast (-O2)",
        }
    }

    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Debug => &["-O0", "-g"],
            Self::FastO2 => &["-O2"],
        }
    }
}

#[derive(Clone, Debug)]
pub struct CppToolchain {
    pub bin_dir: PathBuf,
    pub gxx_path: PathBuf,
    pub gcc_path: PathBuf,
    pub is_bundled: bool,
}

impl CppToolchain {
    pub fn discover() -> Option<Self> {
        let mut candidates: Vec<(PathBuf, bool)> = Vec::new();
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push((dir.join("toolchain"), true));
            if let Some(p1) = dir.parent() {
                candidates.push((p1.join("toolchain"), true));
                if let Some(p2) = p1.parent() {
                    candidates.push((p2.join("toolchain"), true));
                    if let Some(p3) = p2.parent() {
                        candidates.push((p3.join("toolchain"), true));
                    }
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push((cwd.join("toolchain"), true));
        }
        candidates.push((PathBuf::from(r"C:\rustVScode\toolchain"), true));

        let gxx_name = if cfg!(windows) { "g++.exe" } else { "g++" };
        let gcc_name = if cfg!(windows) { "gcc.exe" } else { "gcc" };

        for (root, bundled) in candidates {
            let bin = root.join("bin");
            let gxx = bin.join(gxx_name);
            let gcc = bin.join(gcc_name);
            if gxx.is_file() && gcc.is_file() {
                return Some(Self {
                    bin_dir: bin,
                    gxx_path: gxx,
                    gcc_path: gcc,
                    is_bundled: bundled,
                });
            }
        }

        // System PATH fallback if portable folder was moved or running on Linux
        let sys_candidates: &[(&str, &str)] = if cfg!(windows) {
            &[("g++", "gcc")]
        } else {
            &[("g++", "gcc"), ("clang++", "clang")]
        };
        for &(cxx, cc) in sys_candidates {
            let mut probe = Command::new(cxx);
            probe.arg("--version");
            #[cfg(windows)]
            probe.creation_flags(CREATE_NO_WINDOW);
            if probe.output().is_ok_and(|o| o.status.success()) {
                return Some(Self {
                    bin_dir: PathBuf::new(),
                    gxx_path: PathBuf::from(cxx),
                    gcc_path: PathBuf::from(cc),
                    is_bundled: false,
                });
            }
        }
        None
    }

    fn apply_env(&self, cmd: &mut Command) {
        if !self.bin_dir.as_os_str().is_empty() {
            let mut paths = vec![self.bin_dir.clone()];
            if let Some(existing) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&existing));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

pub enum CppJobResult {
    SyntaxChecked {
        source_path: PathBuf,
        diagnostics: Vec<DiagnosticItem>,
    },
    Built {
        source_path: PathBuf,
        output_exe: Option<PathBuf>,
        run_after: bool,
        elapsed_ms: u128,
        logs: Vec<String>,
        diagnostics: Vec<DiagnosticItem>,
        success: bool,
    },
}

pub struct CppEngine {
    pub toolchain: Option<CppToolchain>,
    pub building: bool,
    pub checking: bool,
    pub last_status: String,
    rx: Option<Receiver<CppJobResult>>,
    check_rx: Option<Receiver<CppJobResult>>,
}

impl Default for CppEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl CppEngine {
    pub fn new() -> Self {
        let toolchain = CppToolchain::discover();
        let last_status = match &toolchain {
            Some(tc) if tc.is_bundled => "Inbuilt C/C++ (GCC 16) Ready".to_string(),
            Some(_) => "System C/C++ Compiler Ready".to_string(),
            None => "C/C++ Toolchain Not Found".to_string(),
        };
        Self {
            toolchain,
            building: false,
            checking: false,
            last_status,
            rx: None,
            check_rx: None,
        }
    }

    pub fn is_cpp_or_c(path: &Path) -> bool {
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "cpp" | "cc" | "cxx" | "c++" | "c" | "h" | "hpp" | "hh" | "hxx"
            )
        })
    }

    pub fn is_compilable_unit(path: &Path) -> bool {
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "cpp" | "cc" | "cxx" | "c++" | "c"
            )
        })
    }

    pub fn check_syntax_async(
        &mut self,
        source_path: PathBuf,
        buffer_content: String,
        std: CppStandard,
        ctx: egui::Context,
    ) {
        if self.checking || !Self::is_cpp_or_c(&source_path) {
            return;
        }
        let Some(tc) = self.toolchain.clone() else {
            return;
        };

        let (tx, rx) = mpsc::channel();
        self.check_rx = Some(rx);
        self.checking = true;

        thread::spawn(move || {
            let ext = source_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("cpp")
                .to_ascii_lowercase();
            let is_c = ext == "c";
            let is_header = matches!(ext.as_str(), "h" | "hpp" | "hh" | "hxx");

            let temp_name = format!(
                "cowcode_chk_{}_{}.{ext}",
                std::process::id(),
                source_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unit")
            );
            let temp_file = std::env::temp_dir().join(temp_name);
            if fs::write(&temp_file, buffer_content.as_bytes()).is_err() {
                let _ = tx.send(CppJobResult::SyntaxChecked {
                    source_path,
                    diagnostics: Vec::new(),
                });
                ctx.request_repaint();
                return;
            }

            let compiler = if is_c { &tc.gcc_path } else { &tc.gxx_path };
            let mut cmd = Command::new(compiler);
            tc.apply_env(&mut cmd);
            cmd.args([
                "-fsyntax-only",
                "-Wall",
                "-Wextra",
                "-fmessage-length=0",
                "-fno-diagnostics-show-caret",
                "-fdiagnostics-color=never",
            ]);
            if is_c {
                cmd.arg("-std=c17");
            } else {
                cmd.arg(std.flag());
            }
            if is_header {
                cmd.args(["-x", "c++-header"]);
            }
            if let Some(parent) = source_path.parent() {
                cmd.arg("-I").arg(parent);
            }
            cmd.arg(&temp_file);

            let diags = match cmd.output() {
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let mut parsed = parse_gcc_diagnostics(&stderr, &source_path);
                    for d in &mut parsed {
                        if d.path == temp_file {
                            d.path = source_path.clone();
                        }
                    }
                    parsed
                }
                Err(_) => Vec::new(),
            };
            let _ = fs::remove_file(&temp_file);

            let _ = tx.send(CppJobResult::SyntaxChecked {
                source_path,
                diagnostics: diags,
            });
            ctx.request_repaint();
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compile_async(
        &mut self,
        source_path: PathBuf,
        source_text: String,
        project_files: Vec<PathBuf>,
        std: CppStandard,
        opt: CppOptLevel,
        place_beside_source: bool,
        run_after: bool,
        ctx: egui::Context,
    ) {
        if self.building {
            return;
        }
        let Some(tc) = self.toolchain.clone() else {
            self.last_status = "C/C++ compiler toolchain missing".to_string();
            return;
        };

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.building = true;
        self.last_status = "Compiling C/C++...".to_string();

        thread::spawn(move || {
            let started = Instant::now();
            let ext = source_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("cpp")
                .to_ascii_lowercase();
            let is_c = ext == "c" && project_files.len() <= 1;

            let stem = source_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("program");
            let suffix = if cfg!(windows) { ".exe" } else { "" };
            let out_exe = if place_beside_source {
                source_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(format!("{stem}{suffix}"))
            } else {
                let build_dir = std::env::temp_dir().join("cowcode_cpp_bin");
                let _ = fs::create_dir_all(&build_dir);
                // Clean up stale temp binaries from finished runs while safely skipping locked active ones
                if let Ok(rd) = fs::read_dir(&build_dir) {
                    let prefix = format!("{stem}_");
                    let exact = format!("{stem}{suffix}");
                    for ent in rd.flatten() {
                        let name = ent.file_name();
                        let s = name.to_string_lossy();
                        let is_seq_bin = s
                            .strip_prefix(&prefix)
                            .and_then(|rest| rest.strip_suffix(suffix))
                            .is_some_and(|digits| {
                                !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
                            });
                        if s == exact || is_seq_bin {
                            let _ = fs::remove_file(ent.path());
                        }
                    }
                }
                let seq = BUILD_SEQ.fetch_add(1, Ordering::Relaxed);
                build_dir.join(format!("{stem}_{seq}{suffix}"))
            };

            let compiler = if is_c { &tc.gcc_path } else { &tc.gxx_path };
            let mut cmd = Command::new(compiler);
            tc.apply_env(&mut cmd);
            if let Some(dir) = source_path.parent() {
                cmd.current_dir(dir);
                cmd.arg("-I").arg(dir);
            }

            if is_c {
                cmd.arg("-std=c17");
            } else {
                cmd.arg(std.flag());
            }
            for f in opt.flags() {
                cmd.arg(f);
            }
            cmd.args([
                "-Wall",
                "-Wextra",
                "-fmessage-length=0",
                "-fno-diagnostics-show-caret",
                "-fdiagnostics-color=never",
                "-pthread",
            ]);
            #[cfg(windows)]
            cmd.args(["-static", "-static-libgcc", "-static-libstdc++"]);

            if project_files.len() > 1 {
                for pf in &project_files {
                    cmd.arg(pf);
                }
            } else {
                cmd.arg(&source_path);
            }

            // Auto-link common Win32 libs referenced in includes so beginners never hit cryptic linker errors
            #[cfg(windows)]
            {
                let lower_src = source_text.to_ascii_lowercase();
                if lower_src.contains("winsock") {
                    cmd.arg("-lws2_32");
                }
                if lower_src.contains("gl/gl.h") || lower_src.contains("gl/glu.h") {
                    cmd.args(["-lopengl32", "-lgdi32"]);
                }
                if lower_src.contains("mmsystem.h") {
                    cmd.arg("-lwinmm");
                }
            }
            #[cfg(not(windows))]
            let _ = source_text;
            cmd.arg("-o").arg(&out_exe);

            let (success, logs, diagnostics) = match cmd.output() {
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
                    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
                    let diags = parse_gcc_diagnostics(&stderr, &source_path);
                    let mut logs = Vec::new();
                    for line in stderr.lines().chain(stdout.lines()) {
                        if !line.trim().is_empty() {
                            logs.push(line.to_string());
                        }
                    }
                    let ok = out.status.success();
                    if ok {
                        logs.push(format!(
                            "Compiled {} cleanly ({} ms)",
                            out_exe.display(),
                            started.elapsed().as_millis()
                        ));
                    } else {
                        logs.push(format!("Build failed (exit: {})", out.status));
                    }
                    (ok, logs, diags)
                }
                Err(e) => (
                    false,
                    vec![format!("Failed to invoke compiler: {e}")],
                    Vec::new(),
                ),
            };

            let _ = tx.send(CppJobResult::Built {
                source_path,
                output_exe: if success { Some(out_exe) } else { None },
                run_after: success && run_after,
                elapsed_ms: started.elapsed().as_millis(),
                logs,
                diagnostics,
                success,
            });
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) -> Vec<CppJobResult> {
        let mut out = Vec::new();
        if let Some(rx) = &self.rx
            && let Ok(res) = rx.try_recv()
        {
            self.building = false;
            if let CppJobResult::Built {
                success,
                elapsed_ms,
                ..
            } = &res
            {
                self.last_status = if *success {
                    format!("C++ Built ({elapsed_ms} ms)")
                } else {
                    "C++ Build Failed".to_string()
                };
            }
            out.push(res);
            self.rx = None;
        }
        if let Some(rx) = &self.check_rx
            && let Ok(res) = rx.try_recv()
        {
            self.checking = false;
            out.push(res);
            self.check_rx = None;
        }
        out
    }
}

/// Collect compilable `.cpp`/`.c` files inside `dir` (non-recursive or clean folder compile).
#[allow(dead_code)]
pub fn collect_cpp_project_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_file() && CppEngine::is_compilable_unit(&p) {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// Parse GCC single-line diagnostics of the form:
/// `path:line:col: severity: message` (preserving Windows `C:\...` drive prefixes).
pub fn parse_gcc_diagnostics(stderr: &str, default_path: &Path) -> Vec<DiagnosticItem> {
    let mut out = Vec::new();
    for raw in stderr.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // Skip Windows drive colon `C:` when scanning colons
        let scan_start = if line.len() >= 2
            && line.as_bytes()[0].is_ascii_alphabetic()
            && line.as_bytes()[1] == b':'
        {
            2
        } else {
            0
        };
        let rest = &line[scan_start..];
        let mut parts = rest.splitn(4, ':');
        let (Some(file_tail), Some(ln_s), Some(col_or_sev), Some(rem)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(ln_1) = ln_s.trim().parse::<usize>() else {
            continue;
        };

        let (col_1, msg_part) = if let Ok(c) = col_or_sev.trim().parse::<usize>() {
            (c, rem)
        } else {
            (1usize, rem)
        };

        let trimmed = msg_part.trim();
        let (severity, msg) = if let Some(m) = trimmed.strip_prefix("fatal error:") {
            (DiagnosticSeverity::Error, m.trim())
        } else if let Some(m) = trimmed.strip_prefix("error:") {
            (DiagnosticSeverity::Error, m.trim())
        } else if let Some(m) = trimmed.strip_prefix("warning:") {
            (DiagnosticSeverity::Warning, m.trim())
        } else if let Some(m) = trimmed.strip_prefix("note:") {
            (DiagnosticSeverity::Info, m.trim())
        } else if col_or_sev.trim() == "error" {
            (DiagnosticSeverity::Error, trimmed)
        } else if col_or_sev.trim() == "warning" {
            (DiagnosticSeverity::Warning, trimmed)
        } else {
            continue;
        };

        let full_path = format!("{}{}", &line[..scan_start], file_tail);
        let path = if full_path.trim().is_empty() {
            default_path.to_path_buf()
        } else {
            PathBuf::from(full_path.trim())
        };

        out.push(DiagnosticItem {
            path,
            line: ln_1.saturating_sub(1),
            col: col_1.saturating_sub(1),
            message: msg.to_string(),
            severity,
        });
        if out.len() >= 250 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_gcc_diagnostic_lines() {
        let sample = "C:\\proj\\main.cpp:12:9: error: 'coutt' was not declared in this scope\n\
                      C:\\proj\\main.cpp:8:5: warning: unused variable 'k' [-Wunused-variable]\n";
        let diags = parse_gcc_diagnostics(sample, Path::new("C:\\proj\\main.cpp"));
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].path, PathBuf::from("C:\\proj\\main.cpp"));
        assert_eq!(diags[0].line, 11);
        assert_eq!(diags[0].col, 8);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
        assert_eq!(diags[1].severity, DiagnosticSeverity::Warning);
    }

    #[test]
    fn discovers_and_compiles_with_inbuilt_toolchain_if_present() {
        let Some(tc) = CppToolchain::discover() else {
            return;
        };
        let suffix = if cfg!(windows) { ".exe" } else { "" };
        let tmp = std::env::temp_dir().join("cowcode_unit_test_cpp.cpp");
        let exe = std::env::temp_dir().join(format!("cowcode_unit_test_cpp{suffix}"));
        let _ = fs::write(
            &tmp,
            "#include <iostream>\nint main(){ std::cout << \"ok\"; return 0; }\n",
        );
        let mut cmd = Command::new(&tc.gxx_path);
        tc.apply_env(&mut cmd);
        cmd.arg("-std=c++20");
        #[cfg(windows)]
        cmd.args(["-static", "-static-libgcc", "-static-libstdc++"]);
        let out = cmd
            .arg(&tmp)
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("invoke g++");
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&exe);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
