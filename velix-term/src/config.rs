use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use velix_core::LanguageId;
use velix_lsp::LspServerOverride;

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

# File explorer sidebar settings
[explorer]
# Sidebar position: \"left\" or \"right\"
position = \"left\"

# Automatic update check & installation settings
[update]
# Automatically check GitHub Releases in the background on startup
check = true
# Automatically install new updates in the background (applied on next launch)
auto_install = false
# Include alpha/beta pre-release versions
include_prerelease = true
# Minimum hours between automatic startup checks (0 = every launch)
check_interval_hours = 6

# Per-language LSP server overrides (optional; auto-detected from PATH if omitted).
# Supported keys: rust, python, javascript (typescript), go, c (cpp), java, zig, json, toml
# When `args` is omitted, built-in presets add default flags automatically
# (e.g. `ty` -> [\"server\"], `pyrefly` -> [\"lsp\"], `jdtls` / `zls` -> []).
#
# [lsp.python]
# command = \"ty\"          # or \"pyrefly\", \"basedpyright\", \"pyright\", \"pylsp\"
# # args = [\"server\"]
#
# [lsp.java]
# command = \"jdtls\"
# # args = [\"-data\", \"/path/to/workspace\"]
#
# [lsp.zig]
# command = \"zls\"
#
# [lsp.rust]
# enabled = false         # disable LSP for a specific language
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

fn default_check_interval_hours() -> u64 {
    6
}

/// Which side of the editor the File Explorer sidebar is docked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExplorerPosition {
    #[default]
    Left,
    Right,
}

impl ExplorerPosition {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" | "l" => Some(Self::Left),
            "right" | "r" => Some(Self::Right),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// File explorer settings under `[explorer]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExplorerConfig {
    #[serde(default)]
    pub position: ExplorerPosition,
}

/// Automatic update check and installation settings under `[update]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    #[serde(default = "default_true")]
    pub check: bool,
    #[serde(default)]
    pub auto_install: bool,
    #[serde(default = "default_true")]
    pub include_prerelease: bool,
    #[serde(default = "default_check_interval_hours")]
    pub check_interval_hours: u64,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            check: true,
            auto_install: false,
            include_prerelease: true,
            check_interval_hours: default_check_interval_hours(),
        }
    }
}

/// Per-language LSP override under `[lsp.<lang>]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspServerConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
}

impl Default for LspServerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            command: None,
            args: None,
        }
    }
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
    #[serde(default)]
    pub explorer: ExplorerConfig,
    #[serde(default)]
    pub update: UpdateConfig,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lsp: BTreeMap<String, LspServerConfig>,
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
            explorer: ExplorerConfig::default(),
            update: UpdateConfig::default(),
            lsp: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn unnamed_clipboard(&self) -> bool {
        matches!(self.clipboard.as_str(), "unnamedplus" | "unnamed")
    }

    /// Convert `[lsp.<lang>]` entries into `LspManager` overrides, returning any
    /// unrecognized language keys so they can be reported in the status bar.
    pub fn lsp_overrides(&self) -> (HashMap<LanguageId, LspServerOverride>, Vec<String>) {
        let mut overrides = HashMap::new();
        let mut unknown = Vec::new();
        for (key, entry) in &self.lsp {
            if let Some(lang) = LanguageId::from_name(key) {
                overrides.insert(
                    lang,
                    LspServerOverride {
                        enabled: entry.enabled,
                        command: entry.command.clone(),
                        args: entry.args.clone(),
                    },
                );
            } else {
                unknown.push(key.clone());
            }
        }
        (overrides, unknown)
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

/// Resolve the default cache directory (`$XDG_CACHE_HOME/velix` or `~/.cache/velix`).
pub fn default_cache_dir() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("velix"));
        }
    }
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".cache").join("velix"))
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

    #[test]
    fn lsp_overrides_parse_and_roundtrip_for_python_java_and_zig() {
        let raw = r#"
[lsp.python]
command = "pyrefly"

[lsp.java]
command = "jdtls"
args = ["-data", "/tmp/ws"]

[lsp.zig]
command = "zls"

[lsp.rust]
enabled = false
"#;
        let cfg: Config = toml::from_str(raw).unwrap();
        let (overrides, unknown) = cfg.lsp_overrides();
        assert!(unknown.is_empty());
        assert_eq!(
            overrides.get(&LanguageId::Python),
            Some(&LspServerOverride {
                enabled: true,
                command: Some("pyrefly".to_string()),
                args: None,
            })
        );
        assert_eq!(
            overrides.get(&LanguageId::Java),
            Some(&LspServerOverride {
                enabled: true,
                command: Some("jdtls".to_string()),
                args: Some(vec!["-data".to_string(), "/tmp/ws".to_string()]),
            })
        );
        assert_eq!(
            overrides.get(&LanguageId::Zig),
            Some(&LspServerOverride {
                enabled: true,
                command: Some("zls".to_string()),
                args: None,
            })
        );
        assert_eq!(
            overrides.get(&LanguageId::Rust),
            Some(&LspServerOverride {
                enabled: false,
                command: None,
                args: None,
            })
        );

        let serialized = toml::to_string_pretty(&cfg).unwrap();
        let reparsed: Config = toml::from_str(&serialized).unwrap();
        assert_eq!(reparsed, cfg);
    }

    #[test]
    fn explorer_position_parses_and_roundtrips() {
        let cfg: Config = toml::from_str("[explorer]\nposition = \"right\"\n").unwrap();
        assert_eq!(cfg.explorer.position, ExplorerPosition::Right);

        let serialized = toml::to_string_pretty(&cfg).unwrap();
        let reparsed: Config = toml::from_str(&serialized).unwrap();
        assert_eq!(reparsed.explorer.position, ExplorerPosition::Right);

        assert_eq!(ExplorerPosition::from_str_opt("left"), Some(ExplorerPosition::Left));
        assert_eq!(ExplorerPosition::from_str_opt("RIGHT"), Some(ExplorerPosition::Right));
        assert_eq!(ExplorerPosition::from_str_opt("top"), None);
    }

    #[test]
    fn update_config_parses_and_roundtrips() {
        let raw = r#"
[update]
check = false
auto_install = true
include_prerelease = false
check_interval_hours = 24
"#;
        let cfg: Config = toml::from_str(raw).unwrap();
        assert!(!cfg.update.check);
        assert!(cfg.update.auto_install);
        assert!(!cfg.update.include_prerelease);
        assert_eq!(cfg.update.check_interval_hours, 24);

        let serialized = toml::to_string_pretty(&cfg).unwrap();
        let reparsed: Config = toml::from_str(&serialized).unwrap();
        assert_eq!(reparsed.update, cfg.update);
    }
}
