use crate::win32::GlassBackdropMode;
use egui::{
    Align2, Color32, CornerRadius, FontId, Margin, Rect, Shadow, Stroke, Style, Ui, Vec2, Visuals,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VsThemeKind {
    #[default]
    LiquidGlassDark,
    LiquidGlassLight,
    DarkModern,
    Dark2026,
    DarkPlus,
    LightModern,
}

#[allow(dead_code)]
impl VsThemeKind {
    pub const ALL: [Self; 6] = [
        Self::LiquidGlassDark,
        Self::LiquidGlassLight,
        Self::DarkModern,
        Self::Dark2026,
        Self::DarkPlus,
        Self::LightModern,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::LiquidGlassDark => "CowCode Liquid Glass",
            Self::LiquidGlassLight => "CowCode Frosted Light",
            Self::DarkModern => "Dark Modern",
            Self::Dark2026 => "2026 Dark",
            Self::DarkPlus => "Dark+ (Visual Studio)",
            Self::LightModern => "Light Modern",
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, Self::LiquidGlassLight | Self::LightModern)
    }

    pub fn is_glass(self) -> bool {
        matches!(self, Self::LiquidGlassDark | Self::LiquidGlassLight)
    }
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct VsTheme {
    pub kind: VsThemeKind,
    pub is_light: bool,
    pub is_glass: bool,

    // Liquid Glass & Specular Borders
    pub glass_rim: Color32,
    pub glass_sheen: Color32,
    pub glass_popup_bg: Color32,
    pub glass_pill_bg: Color32,

    // Chrome & Workbench
    pub title_bar_bg: Color32,
    pub title_bar_fg: Color32,
    pub title_bar_border: Color32,
    pub command_center_bg: Color32,
    pub command_center_hover_bg: Color32,
    pub command_center_border: Color32,

    pub activity_bar_bg: Color32,
    pub activity_bar_fg: Color32,
    pub activity_bar_inactive_fg: Color32,
    pub activity_bar_border: Color32,
    pub activity_bar_active_border: Color32,
    pub activity_bar_badge_bg: Color32,
    pub activity_bar_badge_fg: Color32,

    pub side_bar_bg: Color32,
    pub side_bar_fg: Color32,
    pub side_bar_border: Color32,
    pub side_bar_title_fg: Color32,
    pub side_bar_section_header_bg: Color32,

    pub panel_bg: Color32,
    pub panel_border: Color32,
    pub panel_title_active_fg: Color32,
    pub panel_title_inactive_fg: Color32,
    pub panel_title_active_border: Color32,

    pub status_bar_bg: Color32,
    pub status_bar_fg: Color32,
    pub status_bar_border: Color32,
    pub status_bar_hover_bg: Color32,
    pub status_bar_remote_bg: Color32,
    pub status_bar_remote_fg: Color32,

    // Tabs & Breadcrumbs
    pub tab_strip_bg: Color32,
    pub tab_strip_border: Color32,
    pub tab_active_bg: Color32,
    pub tab_active_fg: Color32,
    pub tab_active_border_top: Color32,
    pub tab_inactive_bg: Color32,
    pub tab_inactive_fg: Color32,
    pub tab_hover_bg: Color32,
    pub tab_border: Color32,

    // Lists, Menus, Inputs & Widgets
    pub list_hover_bg: Color32,
    pub list_active_sel_bg: Color32,
    pub list_active_sel_fg: Color32,
    pub list_inactive_sel_bg: Color32,
    pub list_highlight_fg: Color32,

    pub widget_bg: Color32,
    pub widget_border: Color32,
    pub input_bg: Color32,
    pub input_fg: Color32,
    pub input_border: Color32,
    pub input_placeholder: Color32,
    pub input_option_active_bg: Color32,
    pub input_option_active_border: Color32,

    pub button_bg: Color32,
    pub button_hover_bg: Color32,
    pub button_fg: Color32,
    pub button_secondary_bg: Color32,
    pub button_secondary_hover_bg: Color32,
    pub button_secondary_fg: Color32,

    pub focus_border: Color32,
    pub accent: Color32,
    pub muted_fg: Color32,
    pub disabled_fg: Color32,

    // Editor
    pub editor_bg: Color32,
    pub editor_fg: Color32,
    pub editor_line_highlight: Color32,
    pub editor_line_number_fg: Color32,
    pub editor_line_number_active_fg: Color32,
    pub editor_selection_bg: Color32,
    pub editor_word_highlight_bg: Color32,
    pub editor_find_match_bg: Color32,
    pub editor_find_match_active_bg: Color32,
    pub editor_indent_guide: Color32,
    pub editor_indent_guide_active: Color32,
    pub editor_bracket_match_bg: Color32,
    pub editor_bracket_match_border: Color32,
    pub editor_cursor: Color32,
    pub scrollbar_bg: Color32,
    pub scrollbar_hover_bg: Color32,

    // Git & Diagnostics
    pub git_added: Color32,
    pub git_modified: Color32,
    pub git_deleted: Color32,
    pub git_untracked: Color32,
    pub git_ignored: Color32,
    pub error_fg: Color32,
    pub warning_fg: Color32,
    pub info_fg: Color32,

    // Syntax Token Colors
    pub syn_comment: Color32,
    pub syn_keyword: Color32,
    pub syn_control: Color32,
    pub syn_string: Color32,
    pub syn_number: Color32,
    pub syn_function: Color32,
    pub syn_type: Color32,
    pub syn_variable: Color32,
    pub syn_constant: Color32,
    pub syn_property: Color32,
    pub syn_tag: Color32,
    pub syn_operator: Color32,
    pub syn_escape: Color32,
}

impl VsTheme {
    pub fn from_kind(kind: VsThemeKind) -> Self {
        match kind {
            VsThemeKind::LiquidGlassDark => Self::liquid_glass_dark(),
            VsThemeKind::LiquidGlassLight => Self::liquid_glass_light(),
            VsThemeKind::DarkModern => Self::dark_modern(),
            VsThemeKind::Dark2026 => Self::dark_2026(),
            VsThemeKind::DarkPlus => Self::dark_plus(),
            VsThemeKind::LightModern => Self::light_modern(),
        }
    }

    pub fn backdrop_mode(&self, enable_liquid_glass: bool) -> GlassBackdropMode {
        if self.is_glass && enable_liquid_glass {
            GlassBackdropMode::Acrylic
        } else {
            GlassBackdropMode::Opaque
        }
    }

    pub fn clear_rgba(&self, enable_liquid_glass: bool) -> [f32; 4] {
        if cfg!(windows) && self.is_glass && enable_liquid_glass {
            // Let Windows 11 Acrylic compositor provide translucent frosted blur behind panels
            [0.0, 0.0, 0.0, 0.0]
        } else {
            let [r, g, b, _] = self.editor_bg.to_normalized_gamma_f32();
            [r, g, b, 1.0]
        }
    }

    pub fn liquid_glass_dark() -> Self {
        Self {
            kind: VsThemeKind::LiquidGlassDark,
            is_light: false,
            is_glass: true,
            glass_rim: rgba(0xFF, 0xFF, 0xFF, 0x20),
            glass_sheen: rgba(0xFF, 0xFF, 0xFF, 0x10),
            glass_popup_bg: rgba(0x1D, 0x20, 0x29, 0xEC),
            glass_pill_bg: rgba(0xFF, 0xFF, 0xFF, 0x14),

            title_bar_bg: rgba(0x12, 0x14, 0x1B, 0xBF),
            title_bar_fg: hex(0xE2E6EF),
            title_bar_border: rgba(0xFF, 0xFF, 0xFF, 0x18),
            command_center_bg: rgba(0xFF, 0xFF, 0xFF, 0x12),
            command_center_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x1E),
            command_center_border: rgba(0xFF, 0xFF, 0xFF, 0x24),

            activity_bar_bg: rgba(0x11, 0x13, 0x19, 0xBA),
            activity_bar_fg: hex(0xEEF2FA),
            activity_bar_inactive_fg: hex(0x8891A5),
            activity_bar_border: rgba(0xFF, 0xFF, 0xFF, 0x15),
            activity_bar_active_border: hex(0x47A3FF),
            activity_bar_badge_bg: hex(0x3B9EFF),
            activity_bar_badge_fg: hex(0xFFFFFF),

            side_bar_bg: rgba(0x14, 0x16, 0x1E, 0xC6),
            side_bar_fg: hex(0xD5DCE8),
            side_bar_border: rgba(0xFF, 0xFF, 0xFF, 0x15),
            side_bar_title_fg: hex(0xA6B0C4),
            side_bar_section_header_bg: rgba(0xFF, 0xFF, 0xFF, 0x0A),

            panel_bg: rgba(0x13, 0x15, 0x1D, 0xCA),
            panel_border: rgba(0xFF, 0xFF, 0xFF, 0x18),
            panel_title_active_fg: hex(0xEFF4FF),
            panel_title_inactive_fg: hex(0x8E97AB),
            panel_title_active_border: hex(0x47A3FF),

            status_bar_bg: rgba(0x11, 0x13, 0x19, 0xD4),
            status_bar_fg: hex(0xC6CFDF),
            status_bar_border: rgba(0xFF, 0xFF, 0xFF, 0x16),
            status_bar_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x18),
            status_bar_remote_bg: hex(0x368CF9),
            status_bar_remote_fg: hex(0xFFFFFF),

            tab_strip_bg: rgba(0x13, 0x15, 0x1C, 0xC0),
            tab_strip_border: rgba(0xFF, 0xFF, 0xFF, 0x14),
            tab_active_bg: rgba(0x28, 0x2D, 0x3C, 0xD9),
            tab_active_fg: hex(0xF5F8FF),
            tab_active_border_top: hex(0x47A3FF),
            tab_inactive_bg: Color32::TRANSPARENT,
            tab_inactive_fg: hex(0x8E97AB),
            tab_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x12),
            tab_border: rgba(0xFF, 0xFF, 0xFF, 0x12),

            list_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x14),
            list_active_sel_bg: rgba(0x3B, 0x9E, 0xFF, 0x42),
            list_active_sel_fg: hex(0xFFFFFF),
            list_inactive_sel_bg: rgba(0xFF, 0xFF, 0xFF, 0x1D),
            list_highlight_fg: hex(0x6CB6FF),

            widget_bg: rgba(0x1D, 0x20, 0x2A, 0xEB),
            widget_border: rgba(0xFF, 0xFF, 0xFF, 0x24),
            input_bg: rgba(0x0E, 0x10, 0x16, 0xC8),
            input_fg: hex(0xE8ECF4),
            input_border: rgba(0xFF, 0xFF, 0xFF, 0x24),
            input_placeholder: hex(0x7E8799),
            input_option_active_bg: rgba(0x47, 0xA3, 0xFF, 0x55),
            input_option_active_border: hex(0x47A3FF),

            button_bg: hex(0x368CF9),
            button_hover_bg: hex(0x4B9CFF),
            button_fg: hex(0xFFFFFF),
            button_secondary_bg: rgba(0xFF, 0xFF, 0xFF, 0x18),
            button_secondary_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x28),
            button_secondary_fg: hex(0xE2E7F2),

            focus_border: hex(0x47A3FF),
            accent: hex(0x47A3FF),
            muted_fg: hex(0x8E97AB),
            disabled_fg: hex(0x5B6375),

            // Soft deep midnight glass so syntax colors remain crisp and relaxed
            editor_bg: rgba(0x14, 0x17, 0x1F, 0xE2),
            editor_fg: hex(0xDFE5F1),
            editor_line_highlight: rgba(0xFF, 0xFF, 0xFF, 0x0C),
            editor_line_number_fg: hex(0x5F687B),
            editor_line_number_active_fg: hex(0xC9D3E6),
            editor_selection_bg: rgba(0x47, 0xA3, 0xFF, 0x52),
            editor_word_highlight_bg: rgba(0x47, 0xA3, 0xFF, 0x28),
            editor_find_match_bg: rgba(0xFF, 0xB3, 0x47, 0x4A),
            editor_find_match_active_bg: rgba(0xFF, 0x9F, 0x1C, 0x96),
            editor_indent_guide: rgba(0xFF, 0xFF, 0xFF, 0x15),
            editor_indent_guide_active: rgba(0xFF, 0xFF, 0xFF, 0x35),
            editor_bracket_match_bg: rgba(0x5D, 0xD6, 0xBE, 0x32),
            editor_bracket_match_border: rgba(0x5D, 0xD6, 0xBE, 0x90),
            editor_cursor: hex(0x66B5FF),
            scrollbar_bg: rgba(0xFF, 0xFF, 0xFF, 0x2C),
            scrollbar_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x58),

            git_added: hex(0x52D18A),
            git_modified: hex(0xF0C674),
            git_deleted: hex(0xFF6E7A),
            git_untracked: hex(0x70DF9F),
            git_ignored: hex(0x7A8294),
            error_fg: hex(0xFF6B78),
            warning_fg: hex(0xF5C758),
            info_fg: hex(0x58B4FF),

            // Soft aesthetic pastel dark tokens
            syn_comment: hex(0x6D8B78),
            syn_keyword: hex(0x6CB6FF),
            syn_control: hex(0xCE9BFF),
            syn_string: hex(0xF2A68D),
            syn_number: hex(0xA6E3B7),
            syn_function: hex(0xF4DA92),
            syn_type: hex(0x5ED9C4),
            syn_variable: hex(0xA9DBFF),
            syn_constant: hex(0x70C6FF),
            syn_property: hex(0xA9DBFF),
            syn_tag: hex(0x6CB6FF),
            syn_operator: hex(0xCBD4E6),
            syn_escape: hex(0xF0C87D),
        }
    }

    pub fn liquid_glass_light() -> Self {
        Self {
            kind: VsThemeKind::LiquidGlassLight,
            is_light: true,
            is_glass: true,
            glass_rim: rgba(0xFF, 0xFF, 0xFF, 0xB8),
            glass_sheen: rgba(0xFF, 0xFF, 0xFF, 0x70),
            glass_popup_bg: rgba(0xF6, 0xF8, 0xFC, 0xEC),
            glass_pill_bg: rgba(0x0F, 0x17, 0x2A, 0x10),

            title_bar_bg: rgba(0xEE, 0xF2, 0xF8, 0xC6),
            title_bar_fg: hex(0x1E2430),
            title_bar_border: rgba(0x0F, 0x17, 0x2A, 0x1A),
            command_center_bg: rgba(0xFF, 0xFF, 0xFF, 0xA8),
            command_center_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0xE6),
            command_center_border: rgba(0x0F, 0x17, 0x2A, 0x1E),

            activity_bar_bg: rgba(0xEA, 0xEF, 0xF6, 0xC2),
            activity_bar_fg: hex(0x182030),
            activity_bar_inactive_fg: hex(0x647084),
            activity_bar_border: rgba(0x0F, 0x17, 0x2A, 0x18),
            activity_bar_active_border: hex(0x0A66D6),
            activity_bar_badge_bg: hex(0x0A66D6),
            activity_bar_badge_fg: hex(0xFFFFFF),

            side_bar_bg: rgba(0xF0, 0xF4, 0xFA, 0xCB),
            side_bar_fg: hex(0x283142),
            side_bar_border: rgba(0x0F, 0x17, 0x2A, 0x18),
            side_bar_title_fg: hex(0x5B667A),
            side_bar_section_header_bg: rgba(0x0F, 0x17, 0x2A, 0x0A),

            panel_bg: rgba(0xF0, 0xF4, 0xFA, 0xCC),
            panel_border: rgba(0x0F, 0x17, 0x2A, 0x1A),
            panel_title_active_fg: hex(0x1A2230),
            panel_title_inactive_fg: hex(0x647084),
            panel_title_active_border: hex(0x0A66D6),

            status_bar_bg: rgba(0xEC, 0xF0, 0xF6, 0xD2),
            status_bar_fg: hex(0x364052),
            status_bar_border: rgba(0x0F, 0x17, 0x2A, 0x18),
            status_bar_hover_bg: rgba(0x0F, 0x17, 0x2A, 0x12),
            status_bar_remote_bg: hex(0x0A66D6),
            status_bar_remote_fg: hex(0xFFFFFF),

            tab_strip_bg: rgba(0xED, 0xF1, 0xF7, 0xC6),
            tab_strip_border: rgba(0x0F, 0x17, 0x2A, 0x16),
            tab_active_bg: rgba(0xFF, 0xFF, 0xFF, 0xE6),
            tab_active_fg: hex(0x151B26),
            tab_active_border_top: hex(0x0A66D6),
            tab_inactive_bg: Color32::TRANSPARENT,
            tab_inactive_fg: hex(0x647084),
            tab_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x85),
            tab_border: rgba(0x0F, 0x17, 0x2A, 0x14),

            list_hover_bg: rgba(0x0F, 0x17, 0x2A, 0x10),
            list_active_sel_bg: rgba(0x0A, 0x66, 0xD6, 0x28),
            list_active_sel_fg: hex(0x0E1726),
            list_inactive_sel_bg: rgba(0x0F, 0x17, 0x2A, 0x18),
            list_highlight_fg: hex(0x0A66D6),

            widget_bg: rgba(0xF8, 0xFA, 0xFD, 0xF0),
            widget_border: rgba(0x0F, 0x17, 0x2A, 0x22),
            input_bg: rgba(0xFF, 0xFF, 0xFF, 0xDB),
            input_fg: hex(0x1E2430),
            input_border: rgba(0x0F, 0x17, 0x2A, 0x26),
            input_placeholder: hex(0x7A8499),
            input_option_active_bg: rgba(0x0A, 0x66, 0xD6, 0x32),
            input_option_active_border: hex(0x0A66D6),

            button_bg: hex(0x0A66D6),
            button_hover_bg: hex(0x0857BA),
            button_fg: hex(0xFFFFFF),
            button_secondary_bg: rgba(0x0F, 0x17, 0x2A, 0x14),
            button_secondary_hover_bg: rgba(0x0F, 0x17, 0x2A, 0x22),
            button_secondary_fg: hex(0x283142),

            focus_border: hex(0x0A66D6),
            accent: hex(0x0A66D6),
            muted_fg: hex(0x647084),
            disabled_fg: hex(0x9AA3B5),

            editor_bg: rgba(0xFA, 0xFC, 0xFF, 0xE6),
            editor_fg: hex(0x232936),
            editor_line_highlight: rgba(0x0A, 0x66, 0xD6, 0x0C),
            editor_line_number_fg: hex(0x8892A6),
            editor_line_number_active_fg: hex(0x0A66D6),
            editor_selection_bg: rgba(0x0A, 0x66, 0xD6, 0x36),
            editor_word_highlight_bg: rgba(0x0A, 0x66, 0xD6, 0x1E),
            editor_find_match_bg: rgba(0xEA, 0x5C, 0x00, 0x36),
            editor_find_match_active_bg: rgba(0xF6, 0x99, 0x1C, 0x7A),
            editor_indent_guide: rgba(0x0F, 0x17, 0x2A, 0x18),
            editor_indent_guide_active: rgba(0x0F, 0x17, 0x2A, 0x38),
            editor_bracket_match_bg: rgba(0x00, 0x96, 0x64, 0x20),
            editor_bracket_match_border: rgba(0x00, 0x96, 0x64, 0x80),
            editor_cursor: hex(0x0A66D6),
            scrollbar_bg: rgba(0x0F, 0x17, 0x2A, 0x2A),
            scrollbar_hover_bg: rgba(0x0F, 0x17, 0x2A, 0x52),

            git_added: hex(0x1B8848),
            git_modified: hex(0x9D610B),
            git_deleted: hex(0xD92E3A),
            git_untracked: hex(0x1B8848),
            git_ignored: hex(0x8A93A6),
            error_fg: hex(0xD92E3A),
            warning_fg: hex(0xC27803),
            info_fg: hex(0x0A66D6),

            syn_comment: hex(0x467E56),
            syn_keyword: hex(0x0952B8),
            syn_control: hex(0x8F24BD),
            syn_string: hex(0xB33424),
            syn_number: hex(0x0C7854),
            syn_function: hex(0x745015),
            syn_type: hex(0x16788A),
            syn_variable: hex(0x123278),
            syn_constant: hex(0x0A66D6),
            syn_property: hex(0x123278),
            syn_tag: hex(0x8F2424),
            syn_operator: hex(0x283142),
            syn_escape: hex(0xC43B00),
        }
    }

    pub fn dark_modern() -> Self {
        Self {
            kind: VsThemeKind::DarkModern,
            is_light: false,
            is_glass: false,
            glass_rim: rgba(0xFF, 0xFF, 0xFF, 0x16),
            glass_sheen: rgba(0xFF, 0xFF, 0xFF, 0x0A),
            glass_popup_bg: rgba(0x22, 0x23, 0x26, 0xF5),
            glass_pill_bg: rgba(0xFF, 0xFF, 0xFF, 0x10),

            title_bar_bg: hex(0x181818),
            title_bar_fg: hex(0xCCCCCC),
            title_bar_border: hex(0x2B2B2B),
            command_center_bg: hex(0x222222),
            command_center_hover_bg: hex(0x2A2A2A),
            command_center_border: hex(0x3C3C3C),

            activity_bar_bg: hex(0x181818),
            activity_bar_fg: hex(0xD7D7D7),
            activity_bar_inactive_fg: hex(0x868686),
            activity_bar_border: hex(0x2B2B2B),
            activity_bar_active_border: hex(0x0078D4),
            activity_bar_badge_bg: hex(0x0078D4),
            activity_bar_badge_fg: hex(0xFFFFFF),

            side_bar_bg: hex(0x181818),
            side_bar_fg: hex(0xCCCCCC),
            side_bar_border: hex(0x2B2B2B),
            side_bar_title_fg: hex(0xCCCCCC),
            side_bar_section_header_bg: hex(0x1F1F1F),

            panel_bg: hex(0x181818),
            panel_border: hex(0x2B2B2B),
            panel_title_active_fg: hex(0xCCCCCC),
            panel_title_inactive_fg: hex(0x9D9D9D),
            panel_title_active_border: hex(0x0078D4),

            status_bar_bg: hex(0x181818),
            status_bar_fg: hex(0xCCCCCC),
            status_bar_border: hex(0x2B2B2B),
            status_bar_hover_bg: rgba(0xF1, 0xF1, 0xF1, 0x26),
            status_bar_remote_bg: hex(0x0078D4),
            status_bar_remote_fg: hex(0xFFFFFF),

            tab_strip_bg: hex(0x181818),
            tab_strip_border: hex(0x2B2B2B),
            tab_active_bg: hex(0x1F1F1F),
            tab_active_fg: hex(0xFFFFFF),
            tab_active_border_top: hex(0x0078D4),
            tab_inactive_bg: hex(0x181818),
            tab_inactive_fg: hex(0x9D9D9D),
            tab_hover_bg: hex(0x242424),
            tab_border: hex(0x2B2B2B),

            list_hover_bg: hex(0x2A2D2E),
            list_active_sel_bg: hex(0x04395E),
            list_active_sel_fg: hex(0xFFFFFF),
            list_inactive_sel_bg: hex(0x37373D),
            list_highlight_fg: hex(0x2AAAFF),

            widget_bg: hex(0x202020),
            widget_border: hex(0x313131),
            input_bg: hex(0x2A2A2A),
            input_fg: hex(0xCCCCCC),
            input_border: hex(0x3C3C3C),
            input_placeholder: hex(0x989898),
            input_option_active_bg: rgba(0x24, 0x89, 0xDB, 0x82),
            input_option_active_border: hex(0x2488DB),

            button_bg: hex(0x0078D4),
            button_hover_bg: hex(0x026EC1),
            button_fg: hex(0xFFFFFF),
            button_secondary_bg: hex(0x2B2B2B),
            button_secondary_hover_bg: hex(0x363636),
            button_secondary_fg: hex(0xCCCCCC),

            focus_border: hex(0x0078D4),
            accent: hex(0x0078D4),
            muted_fg: hex(0x9D9D9D),
            disabled_fg: hex(0x666666),

            editor_bg: hex(0x1F1F1F),
            editor_fg: hex(0xCCCCCC),
            editor_line_highlight: rgba(0xFF, 0xFF, 0xFF, 0x0B),
            editor_line_number_fg: hex(0x6E7681),
            editor_line_number_active_fg: hex(0xCCCCCC),
            editor_selection_bg: rgba(0x26, 0x4F, 0x78, 0xCC),
            editor_word_highlight_bg: rgba(0x57, 0x57, 0x57, 0x66),
            editor_find_match_bg: rgba(0xEA, 0x5C, 0x00, 0x55),
            editor_find_match_active_bg: hex(0x9E6A03),
            editor_indent_guide: hex(0x404040),
            editor_indent_guide_active: hex(0x707070),
            editor_bracket_match_bg: rgba(0x00, 0x64, 0x00, 0x2A),
            editor_bracket_match_border: hex(0x888888),
            editor_cursor: hex(0xAEAFAD),
            scrollbar_bg: rgba(0x79, 0x79, 0x79, 0x66),
            scrollbar_hover_bg: rgba(0x64, 0x64, 0x64, 0xB3),

            git_added: hex(0x2EA043),
            git_modified: hex(0xE2C08D),
            git_deleted: hex(0xF85149),
            git_untracked: hex(0x73C991),
            git_ignored: hex(0x8C8C8C),
            error_fg: hex(0xF85149),
            warning_fg: hex(0xCCA700),
            info_fg: hex(0x3794FF),

            syn_comment: hex(0x6A9955),
            syn_keyword: hex(0x569CD6),
            syn_control: hex(0xC586C0),
            syn_string: hex(0xCE9178),
            syn_number: hex(0xB5CEA8),
            syn_function: hex(0xDCDCAA),
            syn_type: hex(0x4EC9B0),
            syn_variable: hex(0x9CDCFE),
            syn_constant: hex(0x4FC1FF),
            syn_property: hex(0x9CDCFE),
            syn_tag: hex(0x569CD6),
            syn_operator: hex(0xD4D4D4),
            syn_escape: hex(0xD7BA7D),
        }
    }

    pub fn dark_2026() -> Self {
        Self {
            kind: VsThemeKind::Dark2026,
            is_light: false,
            is_glass: false,
            glass_rim: rgba(0xFF, 0xFF, 0xFF, 0x16),
            glass_sheen: rgba(0xFF, 0xFF, 0xFF, 0x0A),
            glass_popup_bg: rgba(0x20, 0x21, 0x24, 0xF5),
            glass_pill_bg: rgba(0xFF, 0xFF, 0xFF, 0x10),

            title_bar_bg: hex(0x191A1B),
            title_bar_fg: hex(0xBFBFBF),
            title_bar_border: hex(0x2A2B2C),
            command_center_bg: hex(0x222325),
            command_center_hover_bg: hex(0x2B2C2E),
            command_center_border: hex(0x2E3031),

            activity_bar_bg: hex(0x191A1B),
            activity_bar_fg: hex(0xBFBFBF),
            activity_bar_inactive_fg: hex(0x8C8C8C),
            activity_bar_border: hex(0x2A2B2C),
            activity_bar_active_border: hex(0x2F71E3),
            activity_bar_badge_bg: hex(0x2F71E3),
            activity_bar_badge_fg: hex(0xFFFFFF),

            side_bar_bg: hex(0x191A1B),
            side_bar_fg: hex(0xBFBFBF),
            side_bar_border: hex(0x2A2B2C),
            side_bar_title_fg: hex(0xBFBFBF),
            side_bar_section_header_bg: hex(0x222324),

            panel_bg: hex(0x191A1B),
            panel_border: hex(0x2A2B2C),
            panel_title_active_fg: hex(0xBFBFBF),
            panel_title_inactive_fg: hex(0x8C8C8C),
            panel_title_active_border: hex(0x2F71E3),

            status_bar_bg: hex(0x191A1B),
            status_bar_fg: hex(0x8C8C8C),
            status_bar_border: hex(0x2A2B2C),
            status_bar_hover_bg: hex(0x323233),
            status_bar_remote_bg: hex(0x2F71E3),
            status_bar_remote_fg: hex(0xFFFFFF),

            tab_strip_bg: hex(0x191A1B),
            tab_strip_border: hex(0x2A2B2C),
            tab_active_bg: hex(0x121314),
            tab_active_fg: hex(0xBFBFBF),
            tab_active_border_top: hex(0x2F71E3),
            tab_inactive_bg: hex(0x191A1B),
            tab_inactive_fg: hex(0x8C8C8C),
            tab_hover_bg: hex(0x222325),
            tab_border: hex(0x2A2B2C),

            list_hover_bg: rgba(0xFF, 0xFF, 0xFF, 0x14),
            list_active_sel_bg: rgba(0x2F, 0x71, 0xE3, 0x36),
            list_active_sel_fg: hex(0xEDEDED),
            list_inactive_sel_bg: hex(0x2C2D2E),
            list_highlight_fg: hex(0x528EF2),

            widget_bg: hex(0x202122),
            widget_border: hex(0x2A2B2C),
            input_bg: hex(0x1E1F21),
            input_fg: hex(0xBFBFBF),
            input_border: hex(0x333536),
            input_placeholder: hex(0x555555),
            input_option_active_bg: rgba(0x2F, 0x71, 0xE3, 0x3D),
            input_option_active_border: hex(0x2F71E3),

            button_bg: hex(0x2F71E3),
            button_hover_bg: hex(0x4181EC),
            button_fg: hex(0xFFFFFF),
            button_secondary_bg: hex(0x242526),
            button_secondary_hover_bg: hex(0x303132),
            button_secondary_fg: hex(0xBFBFBF),

            focus_border: hex(0x2F71E3),
            accent: hex(0x3B7CE8),
            muted_fg: hex(0x8C8C8C),
            disabled_fg: hex(0x555555),

            editor_bg: hex(0x121314),
            editor_fg: hex(0xBBBEBF),
            editor_line_highlight: hex(0x242526),
            editor_line_number_fg: hex(0x858889),
            editor_line_number_active_fg: hex(0xBBBEBF),
            editor_selection_bg: rgba(0x2F, 0x71, 0xE3, 0x60),
            editor_word_highlight_bg: rgba(0x2F, 0x71, 0xE3, 0x34),
            editor_find_match_bg: rgba(0x2F, 0x71, 0xE3, 0x58),
            editor_find_match_active_bg: rgba(0x2F, 0x71, 0xE3, 0x98),
            editor_indent_guide: rgba(0x83, 0x84, 0x85, 0x4D),
            editor_indent_guide_active: hex(0x838485),
            editor_bracket_match_bg: rgba(0x2F, 0x71, 0xE3, 0x42),
            editor_bracket_match_border: rgba(0x4B, 0x8B, 0xF0, 0x96),
            editor_cursor: hex(0xBBBEBF),
            scrollbar_bg: rgba(0xA8, 0xA9, 0xAA, 0x85),
            scrollbar_hover_bg: rgba(0xA8, 0xA9, 0xAA, 0x9C),

            git_added: hex(0x72C892),
            git_modified: hex(0xE5BA7D),
            git_deleted: hex(0xF28772),
            git_untracked: hex(0x73C991),
            git_ignored: hex(0x8C8C8C),
            error_fg: hex(0xF48771),
            warning_fg: hex(0xE5BA7D),
            info_fg: hex(0x4584EC),

            syn_comment: hex(0x8B949E),
            syn_keyword: hex(0xFF7B72),
            syn_control: hex(0xFF7B72),
            syn_string: hex(0xA5D6FF),
            syn_number: hex(0x79C0FF),
            syn_function: hex(0xD2A8FF),
            syn_type: hex(0xFFA657),
            syn_variable: hex(0xC9D1D9),
            syn_constant: hex(0x79C0FF),
            syn_property: hex(0x79C0FF),
            syn_tag: hex(0x7EE787),
            syn_operator: hex(0xFF7B72),
            syn_escape: hex(0x7EE787),
        }
    }

    pub fn dark_plus() -> Self {
        let mut s = Self::dark_modern();
        s.kind = VsThemeKind::DarkPlus;
        s.title_bar_bg = hex(0x3C3C3C);
        s.activity_bar_bg = hex(0x333333);
        s.activity_bar_border = hex(0x252526);
        s.activity_bar_active_border = hex(0xFFFFFF);
        s.side_bar_bg = hex(0x252526);
        s.side_bar_border = hex(0x252526);
        s.panel_bg = hex(0x1E1E1E);
        s.panel_border = hex(0x303031);
        s.tab_strip_bg = hex(0x252526);
        s.tab_inactive_bg = hex(0x2D2D2D);
        s.tab_active_bg = hex(0x1E1E1E);
        s.tab_active_border_top = hex(0x007ACC);
        s.editor_bg = hex(0x1E1E1E);
        s.editor_fg = hex(0xD4D4D4);
        s.status_bar_bg = hex(0x007ACC);
        s.status_bar_fg = hex(0xFFFFFF);
        s.status_bar_remote_bg = hex(0x16825D);
        s
    }

    pub fn light_modern() -> Self {
        Self {
            kind: VsThemeKind::LightModern,
            is_light: true,
            is_glass: false,
            glass_rim: rgba(0xFF, 0xFF, 0xFF, 0x80),
            glass_sheen: rgba(0x00, 0x00, 0x00, 0x08),
            glass_popup_bg: rgba(0xFA, 0xFB, 0xFC, 0xF8),
            glass_pill_bg: rgba(0x00, 0x00, 0x00, 0x0C),

            title_bar_bg: hex(0xF8F8F8),
            title_bar_fg: hex(0x1E1E1E),
            title_bar_border: hex(0xE5E5E5),
            command_center_bg: hex(0xFFFFFF),
            command_center_hover_bg: hex(0xF2F2F2),
            command_center_border: hex(0xCECECE),

            activity_bar_bg: hex(0xF8F8F8),
            activity_bar_fg: hex(0x1F1F1F),
            activity_bar_inactive_fg: hex(0x616161),
            activity_bar_border: hex(0xE5E5E5),
            activity_bar_active_border: hex(0x005FB8),
            activity_bar_badge_bg: hex(0x005FB8),
            activity_bar_badge_fg: hex(0xFFFFFF),

            side_bar_bg: hex(0xF8F8F8),
            side_bar_fg: hex(0x3B3B3B),
            side_bar_border: hex(0xE5E5E5),
            side_bar_title_fg: hex(0x3B3B3B),
            side_bar_section_header_bg: hex(0xF0F0F0),

            panel_bg: hex(0xF8F8F8),
            panel_border: hex(0xE5E5E5),
            panel_title_active_fg: hex(0x3B3B3B),
            panel_title_inactive_fg: hex(0x616161),
            panel_title_active_border: hex(0x005FB8),

            status_bar_bg: hex(0xF8F8F8),
            status_bar_fg: hex(0x3B3B3B),
            status_bar_border: hex(0xE5E5E5),
            status_bar_hover_bg: rgba(0x1F, 0x1F, 0x1F, 0x15),
            status_bar_remote_bg: hex(0x005FB8),
            status_bar_remote_fg: hex(0xFFFFFF),

            tab_strip_bg: hex(0xF8F8F8),
            tab_strip_border: hex(0xE5E5E5),
            tab_active_bg: hex(0xFFFFFF),
            tab_active_fg: hex(0x3B3B3B),
            tab_active_border_top: hex(0x005FB8),
            tab_inactive_bg: hex(0xF8F8F8),
            tab_inactive_fg: hex(0x616161),
            tab_hover_bg: hex(0xFFFFFF),
            tab_border: hex(0xE5E5E5),

            list_hover_bg: hex(0xF2F2F2),
            list_active_sel_bg: hex(0xE8E8E8),
            list_active_sel_fg: hex(0x000000),
            list_inactive_sel_bg: hex(0xE4E6F1),
            list_highlight_fg: hex(0x005FB8),

            widget_bg: hex(0xF8F8F8),
            widget_border: hex(0xE5E5E5),
            input_bg: hex(0xFFFFFF),
            input_fg: hex(0x3B3B3B),
            input_border: hex(0xCECECE),
            input_placeholder: hex(0x767676),
            input_option_active_bg: hex(0xBED6ED),
            input_option_active_border: hex(0x005FB8),

            button_bg: hex(0x005FB8),
            button_hover_bg: hex(0x0258A8),
            button_fg: hex(0xFFFFFF),
            button_secondary_bg: hex(0xE5E5E5),
            button_secondary_hover_bg: hex(0xCCCCCC),
            button_secondary_fg: hex(0x3B3B3B),

            focus_border: hex(0x005FB8),
            accent: hex(0x005FB8),
            muted_fg: hex(0x616161),
            disabled_fg: hex(0x9E9E9E),

            editor_bg: hex(0xFFFFFF),
            editor_fg: hex(0x3B3B3B),
            editor_line_highlight: rgba(0x00, 0x00, 0x00, 0x07),
            editor_line_number_fg: hex(0x6E7681),
            editor_line_number_active_fg: hex(0x171184),
            editor_selection_bg: hex(0xADD6FF),
            editor_word_highlight_bg: rgba(0xAD, 0xD6, 0xFF, 0x80),
            editor_find_match_bg: rgba(0xEA, 0x5C, 0x00, 0x44),
            editor_find_match_active_bg: rgba(0xF6, 0xB9, 0x4D, 0xB0),
            editor_indent_guide: hex(0xD3D3D3),
            editor_indent_guide_active: hex(0x939393),
            editor_bracket_match_bg: rgba(0x00, 0x64, 0x00, 0x1A),
            editor_bracket_match_border: hex(0xB9B9B9),
            editor_cursor: hex(0x000000),
            scrollbar_bg: rgba(0x64, 0x64, 0x64, 0x66),
            scrollbar_hover_bg: rgba(0x64, 0x64, 0x64, 0xA8),

            git_added: hex(0x2EA043),
            git_modified: hex(0x895503),
            git_deleted: hex(0xF85149),
            git_untracked: hex(0x007100),
            git_ignored: hex(0x8E8E90),
            error_fg: hex(0xE51400),
            warning_fg: hex(0xBF8803),
            info_fg: hex(0x1A85FF),

            syn_comment: hex(0x008000),
            syn_keyword: hex(0x0000FF),
            syn_control: hex(0xAF00DB),
            syn_string: hex(0xA31515),
            syn_number: hex(0x098658),
            syn_function: hex(0x795E26),
            syn_type: hex(0x267F99),
            syn_variable: hex(0x001080),
            syn_constant: hex(0x0070C1),
            syn_property: hex(0x001080),
            syn_tag: hex(0x800000),
            syn_operator: hex(0x000000),
            syn_escape: hex(0xEE0000),
        }
    }

    #[inline]
    pub fn pressed_accent_bg(&self) -> Color32 {
        self.button_bg.lerp_to_gamma(Color32::BLACK, 0.24)
    }

    #[inline]
    pub fn pressed_secondary_bg(&self) -> Color32 {
        let base = if self.is_light {
            Color32::from_rgb(0xC8, 0xD2, 0xE2)
        } else {
            Color32::from_rgb(0x16, 0x18, 0x1C)
        };
        self.button_secondary_bg.lerp_to_gamma(base, 0.45)
    }

    pub fn apply_to_ctx(&self, ctx: &egui::Context, rounded_corners: bool) {
        let mut style = Style::default();
        let mut visuals = if self.is_light {
            Visuals::light()
        } else {
            Visuals::dark()
        };

        let win_r = if rounded_corners { 11 } else { 4 };
        let ctrl_r = if rounded_corners { 7 } else { 2 };

        visuals.dark_mode = !self.is_light;
        visuals.panel_fill = self.side_bar_bg;
        visuals.window_fill = self.glass_popup_bg;
        visuals.extreme_bg_color = self.input_bg;
        visuals.faint_bg_color = self.list_hover_bg;
        visuals.text_edit_bg_color = Some(self.input_bg);
        visuals.window_stroke = Stroke::new(1.0, self.glass_rim);
        visuals.window_corner_radius = CornerRadius::same(win_r);
        visuals.menu_corner_radius = CornerRadius::same(win_r);
        visuals.window_shadow = Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if self.is_light { 36 } else { 115 }),
        };
        visuals.popup_shadow = visuals.window_shadow;
        visuals.hyperlink_color = self.accent;
        visuals.error_fg_color = self.error_fg;
        visuals.warn_fg_color = self.warning_fg;
        visuals.button_frame = true;
        visuals.collapsing_header_frame = false;
        visuals.indent_has_left_vline = true;
        visuals.selection.bg_fill = self.list_active_sel_bg;
        visuals.selection.stroke = Stroke::new(1.0, self.focus_border);

        visuals.widgets.noninteractive.bg_fill = self.side_bar_bg;
        visuals.widgets.noninteractive.weak_bg_fill = self.side_bar_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.side_bar_border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.side_bar_fg);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(ctrl_r);

        visuals.widgets.inactive.bg_fill = self.input_bg;
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.input_border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.side_bar_fg);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(ctrl_r);

        visuals.widgets.hovered.bg_fill = self.list_hover_bg;
        visuals.widgets.hovered.weak_bg_fill = self.list_hover_bg;
        visuals.widgets.hovered.bg_stroke =
            Stroke::new(1.0, self.focus_border.gamma_multiply(0.55));
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.tab_active_fg);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(ctrl_r);
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = self.pressed_accent_bg();
        visuals.widgets.active.weak_bg_fill = self.list_active_sel_bg;
        visuals.widgets.active.bg_stroke = Stroke::new(1.2, self.focus_border);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.list_active_sel_fg);
        visuals.widgets.active.corner_radius = CornerRadius::same(ctrl_r);
        visuals.widgets.active.expansion = -0.8;

        visuals.widgets.open.bg_fill = self.list_hover_bg;
        visuals.widgets.open.weak_bg_fill = self.list_hover_bg;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.focus_border);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, self.tab_active_fg);
        visuals.widgets.open.corner_radius = CornerRadius::same(ctrl_r);

        style.visuals = visuals;
        style.animation_time = 0.09;
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.spacing.window_margin = Margin::same(8);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.indent = 14.0;
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 7.0;
        style.spacing.scroll.floating_width = 4.0;

        let egui_theme = if self.is_light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        ctx.set_theme(egui_theme);
        ctx.set_style_of(egui_theme, style);
    }
}

/// Computes responsive hover & click-press animation weights `(hover_t, press_t)` in `0.0..=1.0`,
/// holding quick taps briefly at full depth (~85 ms) so rapid clicks still feel crisp and physical.
pub fn tactile_button_state(ui: &mut Ui, resp: &egui::Response) -> (f32, f32) {
    let hovered = resp.hovered();
    if hovered {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let down = resp.is_pointer_button_down_on();
    let clicked = resp.clicked();
    let now = ui.input(|i| i.time);
    let peak_id = resp.id.with("tact_peak");

    let hold_active = ui.ctx().data_mut(|d| {
        if down || clicked {
            d.insert_temp(peak_id, now + 0.085);
            true
        } else if let Some(until) = d.get_temp::<f64>(peak_id) {
            if now < until {
                true
            } else {
                d.remove::<f64>(peak_id);
                false
            }
        } else {
            false
        }
    });

    if hold_active {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }

    let hover_t =
        ui.ctx()
            .animate_bool_with_time(resp.id.with("tact_h"), hovered && !hold_active, 0.09);
    let press_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("tact_p"), hold_active, 0.065);
    (hover_t, press_t)
}

#[inline]
pub fn tactile_rect(rect: Rect, press_t: f32) -> Rect {
    if press_t <= 0.001 {
        rect
    } else {
        rect.shrink(1.0 * press_t)
            .translate(egui::vec2(0.0, 0.9 * press_t))
    }
}

/// Shared tactile pill/action button with hover lift, top glass specular highlight, and physical press depth.
#[allow(clippy::too_many_arguments)]
pub fn tactile_pill_button(
    ui: &mut Ui,
    theme: &VsTheme,
    size: Vec2,
    radius: u8,
    primary: bool,
    label: &str,
    font: FontId,
    active_glow: bool,
    tooltip: Option<&str>,
) -> egui::Response {
    let (raw_rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let (hover_t, press_t) = tactile_button_state(ui, &resp);
    let rect = tactile_rect(raw_rect, press_t);

    let (rest_fill, hover_fill, press_fill, fg) = if primary {
        (
            theme.button_bg,
            theme.button_hover_bg,
            theme.pressed_accent_bg(),
            theme.button_fg,
        )
    } else {
        (
            theme.button_secondary_bg,
            theme.button_secondary_hover_bg,
            theme.pressed_secondary_bg(),
            theme.button_secondary_fg,
        )
    };
    let fill = rest_fill
        .lerp_to_gamma(hover_fill, hover_t)
        .lerp_to_gamma(press_fill, press_t);

    let cr = CornerRadius::same(radius);
    let p = ui.painter();
    p.rect_filled(rect, cr, fill);

    let rim = if active_glow {
        Stroke::new(1.4, theme.list_highlight_fg.gamma_multiply(0.95))
    } else if press_t > 0.05 {
        Stroke::new(
            1.1,
            if primary {
                theme
                    .focus_border
                    .lerp_to_gamma(Color32::WHITE, 0.25 * press_t)
            } else {
                theme.focus_border.gamma_multiply(0.75 * press_t)
            },
        )
    } else if hover_t > 0.02 {
        let base_rim = if primary {
            Color32::from_white_alpha((44.0 * hover_t) as u8)
        } else {
            theme
                .glass_rim
                .lerp_to_gamma(theme.focus_border, 0.4 * hover_t)
        };
        Stroke::new(1.0, base_rim)
    } else if primary {
        Stroke::NONE
    } else {
        Stroke::new(1.0, theme.glass_rim.gamma_multiply(0.75))
    };
    if rim != Stroke::NONE {
        p.rect_stroke(rect, cr, rim, egui::StrokeKind::Inside);
    }

    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label.to_string(),
        font,
        fg,
    );

    if let Some(tip) = tooltip {
        resp.on_hover_text(tip)
    } else {
        resp
    }
}

/// Shared hover/press surface painting for icon and status-bar buttons.
#[allow(clippy::too_many_arguments)]
pub fn paint_tactile_icon_bg(
    ui: &Ui,
    theme: &VsTheme,
    raw_rect: Rect,
    radius: u8,
    active: bool,
    hover_bg: Color32,
    hover_t: f32,
    press_t: f32,
) -> Rect {
    let rect = tactile_rect(raw_rect, press_t * 0.75);
    let cr = CornerRadius::same(radius);
    let base_a = if active { 0.55 } else { 0.0 };
    let vis_a = (base_a + hover_t * (1.0 - base_a)).max(press_t * 0.95);
    if vis_a > 0.02 {
        let fill = if press_t > 0.05 {
            hover_bg.lerp_to_gamma(theme.pressed_secondary_bg(), 0.55 * press_t)
        } else {
            hover_bg.gamma_multiply(vis_a)
        };
        ui.painter().rect_filled(rect, cr, fill);
        if press_t > 0.1 {
            ui.painter().rect_stroke(
                rect,
                cr,
                Stroke::new(1.0, theme.focus_border.gamma_multiply(0.45 * press_t)),
                egui::StrokeKind::Inside,
            );
        }
    }
    rect
}

/// Draw a smooth Liquid Glass surface with clean uniform fill and crisp specular border.
pub fn paint_liquid_glass_panel(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: CornerRadius,
    fill: Color32,
    theme: &VsTheme,
) {
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, theme.glass_rim),
        egui::StrokeKind::Inside,
    );
}

#[inline]
pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let r_p = ((r as u16 * a as u16 + 127) / 255) as u8;
    let g_p = ((g as u16 * a as u16 + 127) / 255) as u8;
    let b_p = ((b as u16 * a as u16 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(r_p, g_p, b_p, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_2026_uses_cobalt_blue_and_tactile_press_depth() {
        let t = VsTheme::dark_2026();
        let target = Color32::from_rgb(0x2F, 0x71, 0xE3);
        assert_eq!(t.button_bg, target);
        assert_eq!(t.focus_border, target);
        assert_eq!(t.status_bar_remote_bg, target);
        assert_eq!(t.tab_active_border_top, target);
        assert_eq!(t.activity_bar_active_border, target);
        assert_ne!(t.pressed_accent_bg(), t.button_bg);

        let r = Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(60.0, 24.0));
        let p = tactile_rect(r, 1.0);
        assert!(p.width() < r.width());
        assert!(p.min.y > r.min.y);
    }
}
