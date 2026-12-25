use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Default `~/.config/velix/config.toml` written automatically on first launch
/// (or via `velix --init-config`) when no config file exists yet.
pub const DEFAULT_CONFIG_TOML: &str = "\
# Velix configuration (~/.config/velix/config.toml)
# Changes made with :set or :theme are saved here automatically.

# Color theme: \"monochrome\", \"catppuccin\", \"tokyonight\", \"gruvbox\", \"helix\"
theme = \"monochrome\"

# System clipboard sync: \"unnamedplus\" (or \"unnamed\") enables sync; \"\" disables
clipboard = \"unnamedplus\"

# Show line numbers and relative line numbers
number = true
relativenumber = true

# Show inline LSP diagnostics
diagnostics = true

# Tab width (1..=16)
tabstop = 4

# Minimum lines to keep visible above and below the cursor
scrolloff = 5
";

fn default_theme() -> String {
    "monochrome".to_string()
}

fn default_clipboard() -> String {
    "unnamedplus".to_string()
}

fn default_true() -> bool {
    true
}

fn default_tabstop() -> usize {
    4
}

fn default_scrolloff() -> usize {
    5
}

/// Persistent user configuration stored at `~/.config/velix/config.toml`
/// (or `$XDG_CONFIG_HOME/velix/config.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_clipboard")]
    pub clipboard: String,
    #[serde(default = "default_true")]
    pub number: bool,
    #[serde(default = "default_true")]
    pub relativenumber: bool,
    #[serde(default = "default_true")]
    pub diagnostics: bool,
    #[serde(default = "default_tabstop")]
    pub tabstop: usize,
    #[serde(default = "default_scrolloff")]
    pub scrolloff: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            clipboard: default_clipboard(),
            number: default_true(),
            relativenumber: default_true(),
            diagnostics: default_true(),
            tabstop: default_tabstop(),
            scrolloff: default_scrolloff(),
        }
    }
}

impl Config {
    pub fn unnamed_clipboard(&self) -> bool {
        matches!(self.clipboard.as_str(), "unnamedplus" | "unnamed")
    }

    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        let mut cfg: Self = toml::from_str(&raw)?;
        cfg.tabstop = cfg.tabstop.clamp(1, 16);
        Ok(cfg)
    }

    /// Create a default `config.toml` at `path` if it does not already exist.
    ///
    /// Returns `Ok(true)` if the file was newly created, or `Ok(false)` if a
    /// file (or symlink) already existed. Never overwrites existing files.
    pub fn ensure_default_file(path: &Path) -> Result<bool> {
        if path.exists() {
            return Ok(false);
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(mut file) => {
                file.write_all(DEFAULT_CONFIG_TOML.as_bytes())?;
                Ok(true)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let body = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, body)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Resolve the default configuration path (`~/.config/velix/config.toml`).
pub fn default_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("velix").join("config.toml"));
        }
    }
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".config").join("velix").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_template_parses_to_default_config() {
        let parsed: Config = toml::from_str(DEFAULT_CONFIG_TOML).unwrap();
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn missing_file_loads_defaults_with_unnamedplus() {
        let dir = std::env::temp_dir().join(format!("velix-cfg-missing-{}", std::process::id()));
        let path = dir.join("config.toml");
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg, Config::default());
        assert_eq!(cfg.theme, "monochrome");
        assert!(cfg.unnamed_clipboard());
    }

    #[test]
    fn ensure_default_file_creates_once_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("velix-cfg-init-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("velix").join("config.toml");

        assert!(Config::ensure_default_file(&path).unwrap());
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG_TOML);
        assert_eq!(Config::load(&path).unwrap(), Config::default());

        // Custom content (including comments or invalid TOML) must never be overwritten
        fs::write(&path, "# user config\ntheme = \"gruvbox\"\n").unwrap();
        assert!(!Config::ensure_default_file(&path).unwrap());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# user config\ntheme = \"gruvbox\"\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_toml_keeps_defaults_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("velix-cfg-roundtrip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "theme = \"tokyonight\"\nclipboard = \"\"\n").unwrap();

        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.theme, "tokyonight");
        assert!(!loaded.unnamed_clipboard());
        assert!(loaded.number);
        assert_eq!(loaded.tabstop, 4);

        loaded.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), loaded);
        let _ = fs::remove_dir_all(&dir);
    }
}
