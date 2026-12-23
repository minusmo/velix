#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Visual,
    VisualLine,
    VisualBlock,
    Replace,
    Command,
    Search { forward: bool },
    /// Helix-style regex selection prompt (`s` select matches, `S` split selection)
    MultiCursorRegex { split: bool },
}

impl Mode {
    pub fn label(&self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "V-LINE",
            Mode::VisualBlock => "V-BLOCK",
            Mode::Replace => "REPLACE",
            Mode::Command => "COMMAND",
            Mode::Search { forward: true } => "SEARCH",
            Mode::Search { forward: false } => "R-SEARCH",
            Mode::MultiCursorRegex { split: false } => "SELECT",
            Mode::MultiCursorRegex { split: true } => "SPLIT",
        }
    }

    pub fn is_visual(&self) -> bool {
        matches!(self, Mode::Visual | Mode::VisualLine | Mode::VisualBlock)
    }

    pub fn is_prompt(&self) -> bool {
        matches!(
            self,
            Mode::Command | Mode::Search { .. } | Mode::MultiCursorRegex { .. }
        )
    }
}
