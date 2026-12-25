use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, bail, Result};

const DEFAULT_WIDTH: u16 = 32;
const MIN_WIDTH: u16 = 18;
const MAX_WIDTH: u16 = 60;
const MAX_FILTER_DEPTH: usize = 6;
const MAX_FILTER_ENTRIES: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub expanded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplorerPrompt {
    Create {
        base_dir: PathBuf,
        input: String,
    },
    Rename {
        target: PathBuf,
        input: String,
    },
    Delete {
        target: PathBuf,
        is_dir: bool,
        input: String,
    },
    Filter {
        input: String,
    },
}

impl ExplorerPrompt {
    pub fn input_mut(&mut self) -> &mut String {
        match self {
            Self::Create { input, .. }
            | Self::Rename { input, .. }
            | Self::Delete { input, .. }
            | Self::Filter { input } => input,
        }
    }
}

pub struct ExplorerState {
    pub root_dir: PathBuf,
    pub entries: Vec<ExplorerEntry>,
    pub selected: usize,
    pub scroll_row: usize,
    pub last_height: usize,
    pub width: u16,
    pub show_hidden: bool,
    pub filter: String,
    pub expanded: HashSet<PathBuf>,
    pub prompt: Option<ExplorerPrompt>,
    pub pending_g: bool,
    pub pending_ctrl_w: bool,
}

impl ExplorerState {
    pub fn new(root_dir: PathBuf) -> Self {
        let canonical = canonical_or_self(&root_dir);
        let mut state = Self {
            root_dir: canonical,
            entries: Vec::new(),
            selected: 0,
            scroll_row: 0,
            last_height: 20,
            width: DEFAULT_WIDTH,
            show_hidden: false,
            filter: String::new(),
            expanded: HashSet::new(),
            prompt: None,
            pending_g: false,
            pending_ctrl_w: false,
        };
        state.refresh();
        state
    }

    pub fn selected_entry(&self) -> Option<&ExplorerEntry> {
        self.entries.get(self.selected)
    }

    pub fn root_label(&self) -> String {
        self.root_dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("{n}/"))
            .unwrap_or_else(|| self.root_dir.display().to_string())
    }

    pub fn relative_display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root_dir)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    pub fn refresh(&mut self) {
        let prev_path = self.selected_entry().map(|e| e.path.clone());
        self.entries.clear();

        let query = self.filter.trim().to_ascii_lowercase();
        if query.is_empty() {
            let mut visited = HashSet::new();
            visited.insert(canonical_or_self(&self.root_dir));
            self.collect_tree(&self.root_dir.clone(), 0, &mut visited);
        } else {
            let mut visited = HashSet::new();
            visited.insert(canonical_or_self(&self.root_dir));
            self.collect_filtered(&self.root_dir.clone(), 0, &query, &mut visited);
            self.entries.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                    .then_with(|| a.name.cmp(&b.name))
            });
        }

        if let Some(prev) = prev_path {
            if let Some(idx) = self.entries.iter().position(|e| e.path == prev) {
                self.selected = idx;
            }
        }
        if self.entries.is_empty() {
            self.selected = 0;
            self.scroll_row = 0;
        } else {
            self.selected = self.selected.min(self.entries.len() - 1);
            self.ensure_visible();
        }
    }

    fn collect_tree(&mut self, dir: &Path, depth: usize, visited: &mut HashSet<PathBuf>) {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<ExplorerEntry> = Vec::new();
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !self.show_hidden && name.starts_with('.') {
                continue;
            }
            let raw_path = entry.path();
            let symlink_meta = fs::symlink_metadata(&raw_path).ok();
            let is_symlink = symlink_meta
                .as_ref()
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            let is_dir = if is_symlink {
                fs::metadata(&raw_path).map(|m| m.is_dir()).unwrap_or(false)
            } else {
                symlink_meta.as_ref().map(|m| m.is_dir()).unwrap_or(false)
            };
            let path = if is_symlink {
                raw_path
            } else {
                canonical_or_self(&raw_path)
            };
            let expanded = is_dir && self.expanded.contains(&path);
            children.push(ExplorerEntry {
                path,
                name,
                depth,
                is_dir,
                is_symlink,
                expanded,
            });
        }

        children.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });

        for child in children {
            let expand_path = (child.is_dir && child.expanded).then(|| child.path.clone());
            self.entries.push(child);
            if let Some(sub) = expand_path {
                let canon = canonical_or_self(&sub);
                if visited.insert(canon.clone()) {
                    self.collect_tree(&sub, depth + 1, visited);
                    visited.remove(&canon);
                }
            }
        }
    }

    fn collect_filtered(
        &mut self,
        dir: &Path,
        depth: usize,
        query: &str,
        visited: &mut HashSet<PathBuf>,
    ) {
        if depth > MAX_FILTER_DEPTH || self.entries.len() >= MAX_FILTER_ENTRIES {
            return;
        }
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        for entry in read_dir.flatten() {
            if self.entries.len() >= MAX_FILTER_ENTRIES {
                break;
            }
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if file_name == ".git" || (!self.show_hidden && file_name.starts_with('.')) {
                continue;
            }
            let raw_path = entry.path();
            let symlink_meta = fs::symlink_metadata(&raw_path).ok();
            let is_symlink = symlink_meta
                .as_ref()
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            let is_dir = if is_symlink {
                fs::metadata(&raw_path).map(|m| m.is_dir()).unwrap_or(false)
            } else {
                symlink_meta.as_ref().map(|m| m.is_dir()).unwrap_or(false)
            };
            let path = if is_symlink {
                raw_path
            } else {
                canonical_or_self(&raw_path)
            };
            let rel = self.relative_display(&path);
            if rel.to_ascii_lowercase().contains(query) {
                self.entries.push(ExplorerEntry {
                    path: path.clone(),
                    name: rel,
                    depth: 0,
                    is_dir,
                    is_symlink,
                    expanded: false,
                });
            }
            if is_dir && depth < MAX_FILTER_DEPTH {
                let canon = canonical_or_self(&path);
                if visited.insert(canon.clone()) {
                    self.collect_filtered(&path, depth + 1, query, visited);
                    visited.remove(&canon);
                }
            }
        }
    }

    /// Expand ancestors and move the cursor onto `target` if it resides under `root_dir`.
    pub fn reveal_path(&mut self, target: &Path) -> bool {
        let canon = canonical_or_self(target);
        let Ok(rel) = canon.strip_prefix(&self.root_dir) else {
            return false;
        };
        if rel.as_os_str().is_empty() {
            return false;
        }
        // If revealing a hidden file/path, automatically turn on hidden visibility so it can be seen.
        if rel
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        {
            self.show_hidden = true;
        }
        let mut cur = self.root_dir.clone();
        let comps: Vec<_> = rel.components().collect();
        for comp in comps.iter().take(comps.len().saturating_sub(1)) {
            cur.push(comp);
            self.expanded.insert(canonical_or_self(&cur));
        }
        self.filter.clear();
        self.refresh();
        if let Some(idx) = self.entries.iter().position(|e| e.path == canon) {
            self.selected = idx;
            self.ensure_visible();
            return true;
        }
        false
    }

    pub fn set_root(&mut self, new_root: PathBuf) {
        let canon = canonical_or_self(&new_root);
        if canon.is_dir() {
            self.root_dir = canon;
            self.filter.clear();
            self.expanded.clear();
            self.selected = 0;
            self.scroll_row = 0;
            self.refresh();
        }
    }

    pub fn go_parent(&mut self) -> bool {
        let Some(parent) = self.root_dir.parent().map(Path::to_path_buf) else {
            return false;
        };
        let old_root = self.root_dir.clone();
        self.root_dir = canonical_or_self(&parent);
        self.filter.clear();
        self.refresh();
        if let Some(idx) = self.entries.iter().position(|e| e.path == old_root) {
            self.selected = idx;
            self.ensure_visible();
        }
        true
    }

    pub fn toggle_dir_selected(&mut self) -> bool {
        let Some(entry) = self.selected_entry().cloned() else {
            return false;
        };
        if !entry.is_dir {
            return false;
        }
        if !self.filter.trim().is_empty() {
            // In filtered flat view, expand and jump into that directory in tree view.
            self.filter.clear();
            self.expanded.insert(entry.path.clone());
            self.reveal_path(&entry.path);
            return true;
        }
        if self.expanded.contains(&entry.path) {
            self.expanded.remove(&entry.path);
        } else {
            self.expanded.insert(entry.path);
        }
        self.refresh();
        true
    }

    pub fn expand_selected_dir(&mut self) -> bool {
        let Some(entry) = self.selected_entry().cloned() else {
            return false;
        };
        if !entry.is_dir {
            return false;
        }
        if !self.filter.trim().is_empty() {
            self.filter.clear();
            self.expanded.insert(entry.path.clone());
            self.reveal_path(&entry.path);
            return true;
        }
        if !self.expanded.contains(&entry.path) {
            self.expanded.insert(entry.path);
            self.refresh();
        }
        true
    }

    /// Collapse an expanded directory, or jump the cursor to the parent directory.
    pub fn collapse_or_parent(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        if entry.is_dir && self.expanded.contains(&entry.path) && self.filter.trim().is_empty() {
            self.expanded.remove(&entry.path);
            self.refresh();
            return;
        }
        if entry.depth > 0 {
            let target_depth = entry.depth - 1;
            for idx in (0..self.selected).rev() {
                if self.entries[idx].depth == target_depth && self.entries[idx].is_dir {
                    self.selected = idx;
                    self.ensure_visible();
                    return;
                }
            }
        }
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.refresh();
    }

    pub fn move_by(&mut self, delta: isize) {
        if self.entries.is_empty() {
            self.selected = 0;
            return;
        }
        let max_idx = self.entries.len() - 1;
        let next = (self.selected as isize + delta).clamp(0, max_idx as isize) as usize;
        self.selected = next;
        self.ensure_visible();
    }

    pub fn jump_top(&mut self) {
        self.selected = 0;
        self.ensure_visible();
    }

    pub fn jump_bottom(&mut self) {
        if !self.entries.is_empty() {
            self.selected = self.entries.len() - 1;
            self.ensure_visible();
        }
    }

    pub fn scroll_half_page(&mut self, down: bool) {
        let step = (self.last_height / 2).max(1) as isize;
        self.move_by(if down { step } else { -step });
    }

    pub fn resize_width(&mut self, delta: i16) {
        let next = (self.width as i16 + delta).clamp(MIN_WIDTH as i16, MAX_WIDTH as i16) as u16;
        self.width = next;
    }

    pub fn ensure_visible(&mut self) {
        let visible = self.last_height.max(1);
        if self.selected < self.scroll_row {
            self.scroll_row = self.selected;
        } else if self.selected >= self.scroll_row + visible {
            self.scroll_row = self.selected + 1 - visible;
        }
        let max_scroll = self.entries.len().saturating_sub(visible);
        if self.scroll_row > max_scroll {
            self.scroll_row = max_scroll;
        }
    }

    /// Directory where `a` (Add/Create) will place a newly created file or folder.
    pub fn target_dir_for_create(&self) -> PathBuf {
        match self.selected_entry() {
            Some(e) if e.is_dir => e.path.clone(),
            Some(e) => e
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.root_dir.clone()),
            None => self.root_dir.clone(),
        }
    }

    /// Create a new file (or directory when `raw_input` ends with `/`) under `base_dir`.
    /// Returns `(canonical_path, is_dir)`.
    pub fn create_entry(&mut self, base_dir: &Path, raw_input: &str) -> Result<(PathBuf, bool)> {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            bail!("Name cannot be empty");
        }
        let is_dir = trimmed.ends_with('/');
        let rel_str = trimmed.trim_end_matches('/');
        if rel_str.is_empty() {
            bail!("Name cannot be empty");
        }
        let rel = validate_relative_path(rel_str)?;
        let target = base_dir.join(rel);
        if target.exists() || fs::symlink_metadata(&target).is_ok() {
            bail!("Already exists: {}", self.relative_display(&target));
        }

        if is_dir {
            fs::create_dir_all(&target)?;
            let canon = canonical_or_self(&target);
            self.expanded.insert(canon.clone());
            self.reveal_path(&canon);
            Ok((canon, true))
        } else {
            if let Some(parent) = target.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)?;
            let canon = canonical_or_self(&target);
            self.reveal_path(&canon);
            Ok((canon, false))
        }
    }

    /// Rename `target` within its parent directory (or relative sub-path).
    /// Returns `(old_path, new_path)`.
    pub fn rename_entry(&mut self, target: &Path, raw_input: &str) -> Result<(PathBuf, PathBuf)> {
        let trimmed = raw_input.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            bail!("Name cannot be empty");
        }
        let rel = validate_relative_path(trimmed)?;
        let parent = target
            .parent()
            .ok_or_else(|| anyhow!("Cannot rename root directory"))?;
        let dest = parent.join(rel);
        if dest == target {
            bail!("Name unchanged");
        }
        if dest.exists() || fs::symlink_metadata(&dest).is_ok() {
            bail!("Target already exists: {}", self.relative_display(&dest));
        }
        if let Some(dest_parent) = dest.parent() {
            if !dest_parent.as_os_str().is_empty() {
                fs::create_dir_all(dest_parent)?;
            }
        }
        let old_canon = canonical_or_self(target);
        fs::rename(target, &dest)?;
        let new_canon = canonical_or_self(&dest);

        // Migrate expanded directory entries under the renamed prefix
        let updated: HashSet<PathBuf> = self
            .expanded
            .drain()
            .map(|p| {
                if let Ok(suffix) = p.strip_prefix(&old_canon) {
                    if suffix.as_os_str().is_empty() {
                        new_canon.clone()
                    } else {
                        new_canon.join(suffix)
                    }
                } else {
                    p
                }
            })
            .collect();
        self.expanded = updated;
        self.reveal_path(&new_canon);
        Ok((old_canon, new_canon))
    }

    /// Delete `target` (file, symlink, or directory). Refuses to delete `root_dir` itself
    /// or paths outside `root_dir`.
    pub fn delete_entry(&mut self, target: &Path) -> Result<()> {
        let canon_root = canonical_or_self(&self.root_dir);
        let meta = fs::symlink_metadata(target)?;
        let is_symlink = meta.file_type().is_symlink();
        let check_path = if is_symlink {
            target
                .parent()
                .map(canonical_or_self)
                .map(|p| p.join(target.file_name().unwrap_or_default()))
                .unwrap_or_else(|| target.to_path_buf())
        } else {
            canonical_or_self(target)
        };
        if check_path == canon_root || !check_path.starts_with(&canon_root) {
            bail!("Refusing to delete path outside explorer root");
        }

        if is_symlink || !meta.is_dir() {
            fs::remove_file(target)?;
        } else {
            fs::remove_dir_all(target)?;
        }
        self.expanded
            .retain(|p| p != &check_path && !p.starts_with(&check_path));
        self.refresh();
        Ok(())
    }
}

fn validate_relative_path(raw: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("Path must be relative and cannot contain '..'");
            }
        }
    }
    if clean.as_os_str().is_empty() {
        bail!("Invalid path");
    }
    Ok(clean)
}

fn canonical_or_self(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("velix-explorer-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/nested")).unwrap();
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("README.md"), "# hi\n").unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        fs::write(dir.join(".env"), "SECRET=1\n").unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(dir.join("src/nested/mod.rs"), "").unwrap();
        dir
    }

    #[test]
    fn sorts_dirs_first_and_toggles_hidden_and_expansion() {
        let root = temp_workspace("tree");
        let mut ex = ExplorerState::new(root.clone());

        // Hidden .env excluded by default; directories before files
        let names: Vec<&str> = ex.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["assets", "src", "Cargo.toml", "README.md"]);

        // Expand `src` (index 1)
        ex.selected = 1;
        assert!(ex.toggle_dir_selected());
        let names: Vec<&str> = ex.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["assets", "src", "nested", "main.rs", "Cargo.toml", "README.md"]
        );
        assert_eq!(ex.entries[2].depth, 1);
        assert_eq!(ex.entries[3].depth, 1);

        // `h` on child `main.rs` jumps back to parent `src`
        ex.selected = 3;
        ex.collapse_or_parent();
        assert_eq!(ex.selected, 1);
        assert_eq!(ex.entries[ex.selected].name, "src");

        // `h` on expanded `src` collapses it
        ex.collapse_or_parent();
        assert!(!ex.entries[1].expanded);
        assert_eq!(ex.entries.len(), 4);

        // Toggle hidden reveals `.env`
        ex.toggle_hidden();
        assert!(ex.entries.iter().any(|e| e.name == ".env"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reveal_path_expands_ancestors_and_selects_nested_file() {
        let root = temp_workspace("reveal");
        let mut ex = ExplorerState::new(root.clone());

        assert!(ex.reveal_path(&root.join("src/nested/mod.rs")));
        let sel = ex.selected_entry().unwrap();
        assert_eq!(sel.name, "mod.rs");
        assert_eq!(sel.depth, 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_rename_delete_and_filter_work_safely() {
        let root = temp_workspace("crud");
        let mut ex = ExplorerState::new(root.clone());

        // Create nested file
        let (created, is_dir) = ex.create_entry(&ex.root_dir.clone(), "src/util/helper.rs").unwrap();
        assert!(!is_dir);
        assert!(created.is_file());
        assert_eq!(ex.selected_entry().unwrap().name, "helper.rs");

        // Create directory
        let (new_dir, is_dir) = ex.create_entry(&ex.root_dir.clone(), "docs/").unwrap();
        assert!(is_dir);
        assert!(new_dir.is_dir());

        // Reject path traversal
        assert!(ex.create_entry(&ex.root_dir.clone(), "../escape.txt").is_err());

        // Rename created file
        let (_, renamed) = ex.rename_entry(&created, "renamed.rs").unwrap();
        assert!(!created.exists());
        assert!(renamed.is_file());
        assert_eq!(ex.selected_entry().unwrap().name, "renamed.rs");

        // Live filter finds nested files even if collapsed
        ex.expanded.clear();
        ex.filter = "renamed".to_string();
        ex.refresh();
        assert_eq!(ex.entries.len(), 1);
        assert!(ex.entries[0].name.ends_with("renamed.rs"));

        // Delete renamed file
        ex.filter.clear();
        ex.refresh();
        ex.delete_entry(&renamed).unwrap();
        assert!(!renamed.exists());

        // Refuses to delete root_dir itself
        assert!(ex.delete_entry(&ex.root_dir.clone()).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
