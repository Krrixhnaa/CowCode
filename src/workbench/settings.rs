use crate::icons::{FONT_CODICON, codicon};
use crate::theme::{VsTheme, VsThemeKind, paint_liquid_glass_panel};
use crate::workbench::cpp::{CppOptLevel, CppStandard};
use egui::{CornerRadius, FontFamily, FontId, RichText, ScrollArea, Stroke, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeFontChoice {
    #[default]
    JetBrainsMono,
    Consolas,
}

impl CodeFontChoice {
    pub const ALL: [Self; 2] = [Self::JetBrainsMono, Self::Consolas];

    pub fn name(self) -> &'static str {
        match self {
            Self::JetBrainsMono => "JetBrains Mono (Soft)",
            Self::Consolas => "Consolas (Classic)",
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: VsThemeKind,
    pub code_font: CodeFontChoice,
    pub font_size: f32,
    pub line_height_mult: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub show_line_numbers: bool,
    pub show_minimap: bool,
    pub show_indent_guides: bool,
    pub auto_close_pairs: bool,
    pub render_whitespace: bool,
    pub auto_save: bool,
    #[serde(skip, default = "default_true")]
    pub liquid_glass: bool,
    #[serde(skip, default = "default_true")]
    pub rounded_corners: bool,
    #[serde(skip, default = "default_true")]
    pub smooth_animations: bool,
    pub cpp_standard: CppStandard,
    pub cpp_opt_level: CppOptLevel,
    pub cpp_place_exe_beside_source: bool,
    pub cpp_live_check: bool,
    pub recent_folders: Vec<PathBuf>,
    pub last_folder: Option<PathBuf>,
    pub sidebar_visible: bool,
    pub panel_visible: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: VsThemeKind::LiquidGlassDark,
            code_font: CodeFontChoice::JetBrainsMono,
            font_size: 14.5,
            line_height_mult: 1.54,
            tab_size: 4,
            insert_spaces: true,
            show_line_numbers: true,
            show_minimap: true,
            show_indent_guides: false,
            auto_close_pairs: true,
            render_whitespace: false,
            auto_save: false,
            liquid_glass: true,
            rounded_corners: true,
            smooth_animations: true,
            cpp_standard: CppStandard::Cpp20,
            cpp_opt_level: CppOptLevel::FastO2,
            cpp_place_exe_beside_source: false,
            cpp_live_check: true,
            recent_folders: Vec::new(),
            last_folder: None,
            sidebar_visible: true,
            panel_visible: false, // Lazy terminal saves ~50 MB RAM on clean launch!
        }
    }
}

impl AppSettings {
    fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("CowCode").join("settings.json"))
    }

    fn legacy_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("RustVSCode").join("settings.json"))
    }

    pub fn load() -> Self {
        if let Some(path) = Self::config_path()
            && let Ok(content) = fs::read_to_string(&path)
        {
            return serde_json::from_str(&content).unwrap_or_default();
        }
        // Migrate prior settings cleanly while keeping CowCode defaults clean if absent
        if let Some(old) = Self::legacy_path()
            && let Ok(content) = fs::read_to_string(&old)
            && let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&content)
        {
            parsed.panel_visible = false;
            return parsed;
        }
        Self::default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn record_recent_folder(&mut self, folder: PathBuf) {
        self.recent_folders.retain(|p| p != &folder);
        self.recent_folders.insert(0, folder.clone());
        self.recent_folders.truncate(10);
        self.last_folder = Some(folder);
        self.save();
    }
}

pub fn render_settings_tab(
    ui: &mut Ui,
    settings: &mut AppSettings,
    search_query: &mut String,
    theme: &VsTheme,
) -> bool {
    let mut changed = false;
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.editor_bg);

    ui.scope(|ui| {
        ui.set_clip_rect(rect);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(32, 20))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(codicon::SETTINGS_GEAR)
                            .font(FontId::new(19.0, FontFamily::Name(FONT_CODICON.into())))
                            .color(theme.accent),
                    );
                    ui.label(
                        RichText::new("CowCode Settings")
                            .size(21.0)
                            .strong()
                            .color(theme.tab_active_fg),
                    );
                });
                ui.add_space(10.0);

                ui.add_sized(
                    vec2((ui.available_width()).min(580.0), 30.0),
                    egui::TextEdit::singleline(search_query).hint_text("Search settings..."),
                );
                ui.add_space(14.0);

                let q = search_query.trim().to_ascii_lowercase();
                ScrollArea::vertical().show(ui, |ui| {
                    let show = |name: &str, desc: &str| {
                        q.is_empty()
                            || name.to_ascii_lowercase().contains(&q)
                            || desc.to_ascii_lowercase().contains(&q)
                    };

                    if show("Workbench: Color Theme", "liquid glass dark modern 2026 light appearance") {
                        setting_block(ui, theme, "Workbench: Color Theme", "Choose between CowCode Liquid Glass, Frosted Light, Dark Modern, 2026 Dark, Dark+, and Light Modern.", |ui| {
                            egui::ComboBox::from_id_salt("settings_theme_combo")
                                .selected_text(settings.theme.name())
                                .show_ui(ui, |ui| {
                                    for kind in VsThemeKind::ALL {
                                        if ui.selectable_value(&mut settings.theme, kind, kind.name()).clicked() {
                                            changed = true;
                                        }
                                    }
                                });
                        });
                    }

                    if show("Editor: Font Family & Size", "jetbrains mono consolas soft aesthetic line height") {
                        setting_block(ui, theme, "Editor: Font Family & Size", "Choose soft aesthetic code typography and comfortable spacing.", |ui| {
                            egui::ComboBox::from_id_salt("settings_font_combo")
                                .selected_text(settings.code_font.name())
                                .show_ui(ui, |ui| {
                                    for f in CodeFontChoice::ALL {
                                        if ui.selectable_value(&mut settings.code_font, f, f.name()).clicked() {
                                            changed = true;
                                        }
                                    }
                                });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Font Size:").size(12.5).color(theme.side_bar_fg));
                                if ui.add(egui::DragValue::new(&mut settings.font_size).range(10.0..=28.0).speed(0.5)).changed() {
                                    changed = true;
                                }
                                ui.add_space(12.0);
                                ui.label(RichText::new("Line Height:").size(12.5).color(theme.side_bar_fg));
                                if ui.add(egui::DragValue::new(&mut settings.line_height_mult).range(1.25..=1.9).speed(0.02)).changed() {
                                    changed = true;
                                }
                            });
                        });
                    }

                    if show(
                        "Editor: Tab Size & Behavior",
                        "spaces minimap line numbers indent guides auto close whitespace auto save",
                    ) {
                        setting_block(ui, theme, "Editor: Formatting & Aids", "Indentation, minimap, line numbers, bracket closing, and Auto Save.", |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Tab Size:").size(12.5).color(theme.side_bar_fg));
                                if ui.add(egui::DragValue::new(&mut settings.tab_size).range(1..=8)).changed() {
                                    changed = true;
                                }
                                ui.add_space(12.0);
                                if ui.checkbox(&mut settings.insert_spaces, "Insert spaces on Tab").changed() {
                                    changed = true;
                                }
                            });
                            ui.add_space(4.0);
                            if ui.checkbox(&mut settings.show_minimap, "Show Minimap").changed() {
                                changed = true;
                            }
                            if ui.checkbox(&mut settings.show_line_numbers, "Show Line Numbers").changed() {
                                changed = true;
                            }
                            if ui.checkbox(&mut settings.show_indent_guides, "Show Indent Guides").changed() {
                                changed = true;
                            }
                            if ui.checkbox(&mut settings.auto_close_pairs, "Auto-close (), [], {}, quotes").changed() {
                                changed = true;
                            }
                            if ui.checkbox(&mut settings.render_whitespace, "Render whitespace dots/arrows").changed() {
                                changed = true;
                            }
                            if ui.checkbox(&mut settings.auto_save, "Enable Auto Save").changed() {
                                changed = true;
                            }
                        });
                    }
                });
            });
    });

    if changed {
        settings.save();
    }
    changed
}

fn setting_block(
    ui: &mut Ui,
    theme: &VsTheme,
    title: &str,
    desc: &str,
    control: impl FnOnce(&mut Ui),
) {
    let w = ui.available_width().clamp(200.0, 620.0);
    let r = CornerRadius::same(11);
    let _resp = egui::Frame::new()
        .fill(theme.side_bar_bg)
        .stroke(Stroke::new(1.0, theme.glass_rim))
        .corner_radius(r)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width((w - 32.0).max(140.0));
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .strong()
                        .size(13.5)
                        .color(theme.tab_active_fg),
                )
                .wrap(),
            );
            ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(theme.muted_fg)).wrap());
            ui.add_space(8.0);
            control(ui);
        });
    let _ = paint_liquid_glass_panel;
    ui.add_space(10.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_defaults_and_json_roundtrip() {
        let s = AppSettings::default();
        assert!(!s.panel_visible);
        assert_eq!(s.tab_size, 4);
        assert!(s.insert_spaces);
        assert!(s.liquid_glass && s.rounded_corners && s.smooth_animations);
        let json = serde_json::to_string(&s).expect("serialize settings");
        let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize settings");
        assert_eq!(decoded.theme, s.theme);
        assert_eq!(decoded.code_font, s.code_font);
        assert_eq!(decoded.tab_size, 4);
        // Even legacy JSON trying to disable these stays enabled
        let forced: AppSettings = serde_json::from_str(
            r#"{"liquid_glass":false,"rounded_corners":false,"smooth_animations":false}"#,
        )
        .expect("deserialize legacy settings");
        assert!(forced.liquid_glass && forced.rounded_corners && forced.smooth_animations);
    }
}
