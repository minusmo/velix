use ratatui::style::{Color, Modifier, Style};
use velix_core::HighlightKind;
use velix_vim::Mode;

#[derive(Debug, Clone)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub fg: Color,
    pub surface: Color,
    pub border: Color,
    pub gutter_fg: Color,
    pub gutter_active_fg: Color,
    pub cursor_line_bg: Color,
    pub selection_bg: Color,
    pub primary_cursor_bg: Color,
    pub primary_cursor_insert_bg: Option<Color>,
    pub primary_cursor_visual_bg: Option<Color>,
    pub primary_cursor_fg: Color,
    pub secondary_cursor_bg: Color,
    pub secondary_cursor_fg: Color,
    pub search_match_bg: Color,
    pub search_match_fg: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub mode_normal_bg: Color,
    pub mode_insert_bg: Color,
    pub mode_visual_bg: Color,
    pub mode_command_bg: Color,
    pub mode_fg: Color,
    pub diag_error: Color,
    pub diag_warn: Color,
    pub diag_info: Color,
    pub accent: Color,
    pub muted: Color,
    /// When true, syntax hierarchy relies on typographic weight/italic (as in monochrome.lua).
    pub typographic_hierarchy: bool,
    // Syntax colors
    pub syn_keyword: Color,
    pub syn_function: Color,
    pub syn_type: Color,
    pub syn_string: Color,
    pub syn_number: Color,
    pub syn_comment: Color,
    pub syn_operator: Color,
    pub syn_variable: Color,
    pub syn_property: Color,
    pub syn_constant: Color,
    pub syn_punctuation: Color,
    pub syn_attribute: Color,
    pub syn_namespace: Color,
    pub syn_macro: Color,
    pub syn_label: Color,
}

impl Theme {
    pub fn by_name(name: &str) -> Option<Self> {
        match name.to_lowercase().as_str() {
            "monochrome" | "mono" | "default" => Some(Self::monochrome()),
            "catppuccin" | "mocha" => Some(Self::catppuccin_mocha()),
            "tokyonight" | "tokyo" => Some(Self::tokyo_night()),
            "gruvbox" => Some(Self::gruvbox_dark()),
            "helix" => Some(Self::helix_default()),
            _ => None,
        }
    }

    /// Ported directly from `minusmo/nvim_new/colors/monochrome.lua`:
    /// Off-white paper (`#f9f9f9`), 6 ink gray shades + typography (bold/italic),
    /// inverted black/white search matches, and mode-reactive cursor colors
    /// (normal = `#D9A21B`, insert = `#E8661C`, visual = `#4A86D4`).
    pub fn monochrome() -> Self {
        let paper_bg = Color::Rgb(250, 250, 250); // #fafafa (bg)
        let comet_bg = Color::Rgb(249, 249, 249); // #f9f9f9 (Normal bg)
        let mantle = Color::Rgb(246, 246, 246); // #f6f6f6 (NormalFloat)
        let surface0 = Color::Rgb(238, 238, 238); // #eeeeee (CursorLine / StatusLine)
        let surface1 = Color::Rgb(192, 192, 192); // #c0c0c0 (LineNr)
        let surface2 = Color::Rgb(224, 224, 224); // #e0e0e0 (FloatBorder)

        let fg = Color::Rgb(21, 21, 21); // #151515
        let subtext = Color::Rgb(64, 64, 64); // #404040

        let jet = Color::Rgb(17, 17, 17); // #111111
        let charcoal = Color::Rgb(30, 30, 30); // #1e1e1e
        let graphite = Color::Rgb(60, 60, 60); // #3c3c3c
        let iron = Color::Rgb(90, 90, 90); // #5a5a5a
        let smoke = Color::Rgb(120, 120, 120); // #787878
        let ash = Color::Rgb(176, 176, 176); // #b0b0b0

        let cursor_normal = Color::Rgb(217, 162, 27); // #D9A21B golden yellow
        let cursor_insert = Color::Rgb(232, 102, 28); // #E8661C orange
        let cursor_visual = Color::Rgb(74, 134, 212); // #4A86D4 blue
        let muted_slate_blue = Color::Rgb(75, 107, 148); // #4B6B94

        Self {
            name: "monochrome",
            bg: comet_bg,
            fg,
            surface: mantle,
            border: surface2,
            gutter_fg: surface1,
            gutter_active_fg: graphite,
            cursor_line_bg: surface0,
            selection_bg: Color::Rgb(216, 216, 216), // #d8d8d8
            primary_cursor_bg: cursor_normal,
            primary_cursor_insert_bg: Some(cursor_insert),
            primary_cursor_visual_bg: Some(cursor_visual),
            primary_cursor_fg: paper_bg,
            secondary_cursor_bg: muted_slate_blue,
            secondary_cursor_fg: paper_bg,
            search_match_bg: jet,
            search_match_fg: paper_bg,
            status_bg: surface0,
            status_fg: fg,
            mode_normal_bg: cursor_normal,
            mode_insert_bg: cursor_insert,
            mode_visual_bg: cursor_visual,
            mode_command_bg: jet,
            mode_fg: paper_bg,
            diag_error: jet,
            diag_warn: graphite,
            diag_info: iron,
            accent: jet,
            muted: smoke,
            typographic_hierarchy: true,
            syn_keyword: jet,
            syn_function: charcoal,
            syn_type: graphite,
            syn_string: iron,
            syn_number: graphite,
            syn_comment: ash,
            syn_operator: iron,
            syn_variable: fg,
            syn_property: graphite,
            syn_constant: charcoal,
            syn_punctuation: subtext,
            syn_attribute: smoke,
            syn_namespace: charcoal,
            syn_macro: iron,
            syn_label: smoke,
        }
    }

    pub fn catppuccin_mocha() -> Self {
        Self {
            name: "catppuccin",
            bg: Color::Rgb(30, 30, 46),
            fg: Color::Rgb(205, 214, 244),
            surface: Color::Rgb(24, 24, 37),
            border: Color::Rgb(88, 91, 112),
            gutter_fg: Color::Rgb(108, 112, 134),
            gutter_active_fg: Color::Rgb(180, 190, 254),
            cursor_line_bg: Color::Rgb(42, 43, 60),
            selection_bg: Color::Rgb(69, 71, 90),
            primary_cursor_bg: Color::Rgb(245, 224, 220),
            primary_cursor_insert_bg: Some(Color::Rgb(166, 227, 161)),
            primary_cursor_visual_bg: None,
            primary_cursor_fg: Color::Rgb(30, 30, 46),
            secondary_cursor_bg: Color::Rgb(203, 166, 247),
            secondary_cursor_fg: Color::Rgb(30, 30, 46),
            search_match_bg: Color::Rgb(249, 226, 175),
            search_match_fg: Color::Rgb(30, 30, 46),
            status_bg: Color::Rgb(24, 24, 37),
            status_fg: Color::Rgb(205, 214, 244),
            mode_normal_bg: Color::Rgb(137, 180, 250),
            mode_insert_bg: Color::Rgb(166, 227, 161),
            mode_visual_bg: Color::Rgb(203, 166, 247),
            mode_command_bg: Color::Rgb(250, 179, 135),
            mode_fg: Color::Rgb(17, 17, 27),
            diag_error: Color::Rgb(243, 139, 168),
            diag_warn: Color::Rgb(249, 226, 175),
            diag_info: Color::Rgb(137, 220, 235),
            accent: Color::Rgb(180, 190, 254),
            muted: Color::Rgb(127, 132, 156),
            typographic_hierarchy: false,
            syn_keyword: Color::Rgb(203, 166, 247),
            syn_function: Color::Rgb(137, 180, 250),
            syn_type: Color::Rgb(249, 226, 175),
            syn_string: Color::Rgb(166, 227, 161),
            syn_number: Color::Rgb(250, 179, 135),
            syn_comment: Color::Rgb(108, 112, 134),
            syn_operator: Color::Rgb(137, 220, 235),
            syn_variable: Color::Rgb(205, 214, 244),
            syn_property: Color::Rgb(180, 190, 254),
            syn_constant: Color::Rgb(250, 179, 135),
            syn_punctuation: Color::Rgb(147, 153, 178),
            syn_attribute: Color::Rgb(249, 226, 175),
            syn_namespace: Color::Rgb(242, 205, 205),
            syn_macro: Color::Rgb(245, 194, 231),
            syn_label: Color::Rgb(116, 199, 236),
        }
    }

    pub fn tokyo_night() -> Self {
        Self {
            name: "tokyonight",
            bg: Color::Rgb(26, 27, 38),
            fg: Color::Rgb(192, 202, 245),
            surface: Color::Rgb(22, 22, 30),
            border: Color::Rgb(65, 72, 104),
            gutter_fg: Color::Rgb(86, 95, 137),
            gutter_active_fg: Color::Rgb(122, 162, 247),
            cursor_line_bg: Color::Rgb(36, 40, 59),
            selection_bg: Color::Rgb(51, 70, 124),
            primary_cursor_bg: Color::Rgb(192, 202, 245),
            primary_cursor_insert_bg: Some(Color::Rgb(158, 206, 106)),
            primary_cursor_visual_bg: None,
            primary_cursor_fg: Color::Rgb(26, 27, 38),
            secondary_cursor_bg: Color::Rgb(187, 154, 247),
            secondary_cursor_fg: Color::Rgb(26, 27, 38),
            search_match_bg: Color::Rgb(224, 175, 104),
            search_match_fg: Color::Rgb(26, 27, 38),
            status_bg: Color::Rgb(22, 22, 30),
            status_fg: Color::Rgb(192, 202, 245),
            mode_normal_bg: Color::Rgb(122, 162, 247),
            mode_insert_bg: Color::Rgb(158, 206, 106),
            mode_visual_bg: Color::Rgb(187, 154, 247),
            mode_command_bg: Color::Rgb(224, 175, 104),
            mode_fg: Color::Rgb(22, 22, 30),
            diag_error: Color::Rgb(247, 118, 142),
            diag_warn: Color::Rgb(224, 175, 104),
            diag_info: Color::Rgb(125, 207, 255),
            accent: Color::Rgb(122, 162, 247),
            muted: Color::Rgb(86, 95, 137),
            typographic_hierarchy: false,
            syn_keyword: Color::Rgb(187, 154, 247),
            syn_function: Color::Rgb(122, 162, 247),
            syn_type: Color::Rgb(42, 195, 222),
            syn_string: Color::Rgb(158, 206, 106),
            syn_number: Color::Rgb(255, 158, 100),
            syn_comment: Color::Rgb(86, 95, 137),
            syn_operator: Color::Rgb(137, 221, 255),
            syn_variable: Color::Rgb(192, 202, 245),
            syn_property: Color::Rgb(115, 218, 202),
            syn_constant: Color::Rgb(255, 158, 100),
            syn_punctuation: Color::Rgb(137, 221, 255),
            syn_attribute: Color::Rgb(224, 175, 104),
            syn_namespace: Color::Rgb(125, 207, 255),
            syn_macro: Color::Rgb(247, 118, 142),
            syn_label: Color::Rgb(125, 207, 255),
        }
    }

    pub fn gruvbox_dark() -> Self {
        Self {
            name: "gruvbox",
            bg: Color::Rgb(40, 40, 40),
            fg: Color::Rgb(235, 219, 178),
            surface: Color::Rgb(29, 32, 33),
            border: Color::Rgb(102, 92, 84),
            gutter_fg: Color::Rgb(124, 111, 100),
            gutter_active_fg: Color::Rgb(250, 189, 47),
            cursor_line_bg: Color::Rgb(60, 56, 54),
            selection_bg: Color::Rgb(80, 73, 69),
            primary_cursor_bg: Color::Rgb(235, 219, 178),
            primary_cursor_insert_bg: Some(Color::Rgb(184, 187, 38)),
            primary_cursor_visual_bg: None,
            primary_cursor_fg: Color::Rgb(40, 40, 40),
            secondary_cursor_bg: Color::Rgb(211, 134, 155),
            secondary_cursor_fg: Color::Rgb(40, 40, 40),
            search_match_bg: Color::Rgb(250, 189, 47),
            search_match_fg: Color::Rgb(40, 40, 40),
            status_bg: Color::Rgb(60, 56, 54),
            status_fg: Color::Rgb(235, 219, 178),
            mode_normal_bg: Color::Rgb(131, 165, 152),
            mode_insert_bg: Color::Rgb(184, 187, 38),
            mode_visual_bg: Color::Rgb(254, 128, 25),
            mode_command_bg: Color::Rgb(250, 189, 47),
            mode_fg: Color::Rgb(40, 40, 40),
            diag_error: Color::Rgb(251, 73, 52),
            diag_warn: Color::Rgb(250, 189, 47),
            diag_info: Color::Rgb(131, 165, 152),
            accent: Color::Rgb(250, 189, 47),
            muted: Color::Rgb(146, 131, 116),
            typographic_hierarchy: false,
            syn_keyword: Color::Rgb(251, 73, 52),
            syn_function: Color::Rgb(184, 187, 38),
            syn_type: Color::Rgb(250, 189, 47),
            syn_string: Color::Rgb(184, 187, 38),
            syn_number: Color::Rgb(211, 134, 155),
            syn_comment: Color::Rgb(146, 131, 116),
            syn_operator: Color::Rgb(254, 128, 25),
            syn_variable: Color::Rgb(235, 219, 178),
            syn_property: Color::Rgb(131, 165, 152),
            syn_constant: Color::Rgb(211, 134, 155),
            syn_punctuation: Color::Rgb(168, 153, 132),
            syn_attribute: Color::Rgb(142, 192, 124),
            syn_namespace: Color::Rgb(131, 165, 152),
            syn_macro: Color::Rgb(142, 192, 124),
            syn_label: Color::Rgb(254, 128, 25),
        }
    }

    pub fn helix_default() -> Self {
        Self {
            name: "helix",
            bg: Color::Rgb(40, 23, 51),
            fg: Color::Rgb(220, 215, 235),
            surface: Color::Rgb(30, 17, 40),
            border: Color::Rgb(105, 80, 130),
            gutter_fg: Color::Rgb(115, 95, 135),
            gutter_active_fg: Color::Rgb(210, 165, 255),
            cursor_line_bg: Color::Rgb(54, 34, 70),
            selection_bg: Color::Rgb(84, 52, 110),
            primary_cursor_bg: Color::Rgb(164, 160, 232),
            primary_cursor_insert_bg: Some(Color::Rgb(159, 219, 168)),
            primary_cursor_visual_bg: None,
            primary_cursor_fg: Color::Rgb(30, 17, 40),
            secondary_cursor_bg: Color::Rgb(244, 120, 104),
            secondary_cursor_fg: Color::Rgb(30, 17, 40),
            search_match_bg: Color::Rgb(239, 186, 93),
            search_match_fg: Color::Rgb(30, 17, 40),
            status_bg: Color::Rgb(30, 17, 40),
            status_fg: Color::Rgb(220, 215, 235),
            mode_normal_bg: Color::Rgb(164, 160, 232),
            mode_insert_bg: Color::Rgb(159, 219, 168),
            mode_visual_bg: Color::Rgb(219, 191, 239),
            mode_command_bg: Color::Rgb(244, 120, 104),
            mode_fg: Color::Rgb(25, 15, 35),
            diag_error: Color::Rgb(244, 120, 104),
            diag_warn: Color::Rgb(239, 186, 93),
            diag_info: Color::Rgb(164, 160, 232),
            accent: Color::Rgb(219, 191, 239),
            muted: Color::Rgb(135, 115, 155),
            typographic_hierarchy: false,
            syn_keyword: Color::Rgb(219, 191, 239),
            syn_function: Color::Rgb(164, 160, 232),
            syn_type: Color::Rgb(239, 186, 93),
            syn_string: Color::Rgb(159, 219, 168),
            syn_number: Color::Rgb(244, 120, 104),
            syn_comment: Color::Rgb(120, 100, 140),
            syn_operator: Color::Rgb(244, 120, 104),
            syn_variable: Color::Rgb(220, 215, 235),
            syn_property: Color::Rgb(164, 160, 232),
            syn_constant: Color::Rgb(239, 186, 93),
            syn_punctuation: Color::Rgb(170, 150, 190),
            syn_attribute: Color::Rgb(239, 186, 93),
            syn_namespace: Color::Rgb(219, 191, 239),
            syn_macro: Color::Rgb(244, 120, 104),
            syn_label: Color::Rgb(159, 219, 168),
        }
    }

    pub fn primary_cursor_style(&self, mode: Mode) -> Style {
        let bg = match mode {
            Mode::Insert => self
                .primary_cursor_insert_bg
                .unwrap_or(self.primary_cursor_bg),
            Mode::Visual | Mode::VisualLine | Mode::VisualBlock => self
                .primary_cursor_visual_bg
                .unwrap_or(self.primary_cursor_bg),
            _ => self.primary_cursor_bg,
        };
        Style::default()
            .fg(self.primary_cursor_fg)
            .bg(bg)
            .add_modifier(Modifier::BOLD)
    }

    pub fn mode_style(&self, mode: Mode) -> Style {
        let bg = match mode {
            Mode::Normal => self.mode_normal_bg,
            Mode::Insert | Mode::Replace => self.mode_insert_bg,
            Mode::Visual | Mode::VisualLine | Mode::VisualBlock => self.mode_visual_bg,
            Mode::Command | Mode::Search { .. } | Mode::MultiCursorRegex { .. } => {
                self.mode_command_bg
            }
        };
        Style::default()
            .bg(bg)
            .fg(self.mode_fg)
            .add_modifier(Modifier::BOLD)
    }

    pub fn highlight_style(&self, kind: HighlightKind) -> Style {
        let color = match kind {
            HighlightKind::Keyword => self.syn_keyword,
            HighlightKind::Function => self.syn_function,
            HighlightKind::Type => self.syn_type,
            HighlightKind::String => self.syn_string,
            HighlightKind::Number => self.syn_number,
            HighlightKind::Comment => self.syn_comment,
            HighlightKind::Operator => self.syn_operator,
            HighlightKind::Variable => self.syn_variable,
            HighlightKind::Property => self.syn_property,
            HighlightKind::Constant => self.syn_constant,
            HighlightKind::Punctuation => self.syn_punctuation,
            HighlightKind::Attribute => self.syn_attribute,
            HighlightKind::Namespace => self.syn_namespace,
            HighlightKind::Macro => self.syn_macro,
            HighlightKind::Label => self.syn_label,
        };
        let mut style = Style::default().fg(color);
        if kind == HighlightKind::Comment {
            return style.add_modifier(Modifier::ITALIC);
        }
        if self.typographic_hierarchy {
            style = match kind {
                HighlightKind::Keyword | HighlightKind::Constant | HighlightKind::Namespace => {
                    style.add_modifier(Modifier::BOLD)
                }
                HighlightKind::Function => {
                    style.add_modifier(Modifier::BOLD | Modifier::ITALIC)
                }
                HighlightKind::Type | HighlightKind::String => {
                    style.add_modifier(Modifier::ITALIC)
                }
                _ => style,
            };
        }
        style
    }
}
