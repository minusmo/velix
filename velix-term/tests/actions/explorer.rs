//! The file explorer in the sidebar.

use crate::harness::{Editor, Setup};

/// The explorer, opened from `a.txt`.
///
/// ```text
/// ▸ dir/        (holds sub/deep.txt and b.txt)
///   a.txt
///   z.txt
/// ```
fn start() -> Editor {
    let mut ed = project().open("a.txt", "a\n").start();
    ed.press(" e");
    assert_eq!(selected(&ed), "a.txt");
    ed
}

fn project() -> Setup {
    Setup::new()
        .file("dir/b.txt", "b\n")
        .file("dir/sub/deep.txt", "deep\n")
        .file("z.txt", "z\n")
        .file(".hidden", "h\n")
}

/// The rows of the tree, as shown in a sidebar on the left.
fn tree(ed: &Editor) -> Vec<String> {
    let lines = ed.screen_lines();
    lines[1..lines.len() - 3]
        .iter()
        .map(|row| {
            let inside = row.strip_prefix('│').unwrap();
            let end = inside.find('│').map(|first| {
                // Nested rows are drawn with bars of their own.
                inside[first..].find("  │").map_or(first, |more| first + more)
            });
            inside[..end.unwrap()].trim_end().to_string()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

/// The path of the selected entry, from the status line.
fn selected(ed: &Editor) -> String {
    let line = ed.status_line();
    let rest = line.split_once(" EXPLORER ").unwrap_or_else(|| panic!("not in the explorer: {line}")).1;
    rest.split_once(" a:new").unwrap().0.trim().to_string()
}

fn in_explorer(ed: &Editor) -> bool {
    ed.status_line().contains(" EXPLORER ")
}

fn is_open(ed: &Editor) -> bool {
    ed.screen().contains("project/")
}

/// An explorer with 100 files, `f00` to `f99`, on the first one.
fn many() -> Editor {
    let mut setup = Setup::new();
    for n in 0..100 {
        setup = setup.file(&format!("f{n:02}"), "");
    }
    let mut ed = setup.start();
    ed.press(" e");
    assert_eq!(selected(&ed), "f00");
    ed
}

crate::scenarios! {
    ["explorer:j", "explorer:<Down>", "explorer:k", "explorer:<Up>", "explorer:gg", "explorer:G"]
    fn moving_through_the_tree() {
        let mut ed = start();
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
        for (key, path) in [
            ("j", "z.txt"), ("j", "z.txt"), ("k", "a.txt"), ("k", "dir"), ("k", "dir"),
            ("<Down>", "a.txt"), ("<Up>", "dir"), ("G", "z.txt"), ("gg", "dir"),
        ] {
            ed.press(key);
            assert_eq!(selected(&ed), path, "after {key}");
        }
    }

    ["explorer:<C-d>", "explorer:<C-u>", "explorer:<PageDown>", "explorer:<PageUp>"]
    fn scrolling_half_a_page() {
        for (down, up) in [("<C-d>", "<C-u>"), ("<PageDown>", "<PageUp>")] {
            let mut ed = many();
            // The sidebar shows 26 entries.
            ed.press(down);
            assert_eq!(selected(&ed), "f13");
            ed.press(down);
            ed.press(down);
            assert_eq!(selected(&ed), "f39");
            ed.assert_screen("f39");
            ed.assert_not_on_screen("f00");
            ed.press(up);
            assert_eq!(selected(&ed), "f26");
            ed.press(up);
            ed.press(up);
            assert_eq!(selected(&ed), "f00");
            ed.assert_screen("f00");
        }
    }

    ["explorer:<CR>", "explorer:o", "explorer:l", "explorer:<Right>"]
    fn opening_files_and_directories() {
        for key in ["<CR>", "o", "l", "<Right>"] {
            let mut ed = start();
            ed.press("gg");
            ed.press(key);
            assert_eq!(tree(&ed), ["▾ dir/", "│ ▸ sub/", "│   b.txt", "• a.txt", "  z.txt"]);
            assert_eq!(selected(&ed), "dir");
            ed.press("jj");
            ed.press(key);
            assert_eq!(ed.file_name(), "b.txt");
            assert!(!in_explorer(&ed) && is_open(&ed));
        }
    }

    ["explorer:<CR>", "explorer:o", "explorer:<Space>", "explorer:h", "explorer:<Left>"]
    fn closing_a_directory() {
        for key in ["<CR>", "o", "<Space>", "h", "<Left>"] {
            let mut ed = start();
            ed.press("ggl");
            assert_eq!(tree(&ed).len(), 5);
            ed.press(key);
            assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
        }
    }

    ["explorer:l", "explorer:<Right>"]
    fn l_never_closes_a_directory() {
        for key in ["l", "<Right>"] {
            let mut ed = start();
            ed.press("gg");
            ed.press(key);
            ed.press(key);
            assert_eq!(tree(&ed).len(), 5);
        }
    }

    ["explorer:h", "explorer:<Left>"]
    fn h_goes_to_the_parent_directory() {
        for key in ["h", "<Left>"] {
            let mut ed = start();
            ed.press("ggljljj");
            assert_eq!(selected(&ed), "dir/b.txt");
            ed.press("k");
            assert_eq!(selected(&ed), "dir/sub/deep.txt");
            ed.press(key);
            assert_eq!(selected(&ed), "dir/sub");
            ed.press(key);
            assert_eq!(selected(&ed), "dir/sub", "closes it first");
            ed.press(key);
            assert_eq!(selected(&ed), "dir");
            ed.press(&format!("{key}{key}"));
            assert_eq!(selected(&ed), "dir", "there is no parent to go to");
        }
    }

    ["explorer:p", "explorer:<Space>"]
    fn previewing_a_file_stays_in_the_explorer() {
        for key in ["p", "<Space>"] {
            let mut ed = start();
            ed.press("G");
            ed.press(key);
            assert!(in_explorer(&ed));
            assert_eq!(ed.file_name(), "z.txt");
            assert_eq!(tree(&ed), ["▸ dir/", "  a.txt", "• z.txt"]);
        }
        let mut ed = start();
        ed.press("ggp");
        assert_eq!((ed.file_name(), tree(&ed).len()), ("a.txt".into(), 3));
    }

    ["explorer:v", "explorer:s"]
    fn opening_a_file_in_a_new_window() {
        for (key, side_by_side) in [("v", true), ("s", false)] {
            let mut ed = start();
            ed.press("G");
            ed.press(key);
            assert_eq!(ed.windows(), ["a.txt", "z.txt"]);
            assert_eq!(ed.file_name(), "z.txt");
            assert!(!in_explorer(&ed));
            // The titles of the windows are in the same row or not.
            assert_eq!(ed.screen_lines()[0].contains("z.txt"), side_by_side);
            ed.press(" Egg");
            ed.press(key);
            assert!(in_explorer(&ed));
            assert_eq!(ed.windows().len(), 2, "a directory has no window");
        }
    }

    ["explorer:a", "explorer-prompt:create {text}", "explorer-prompt:create <CR>"]
    fn creating_files_and_directories() {
        let mut ed = start();
        ed.press("a");
        ed.assert_screen("New in project/");
        ed.press("new.txt<CR>");
        assert!(ed.exists("new.txt"));
        ed.assert_status("Created new.txt");
        assert_eq!(ed.file_name(), "new.txt");
        assert!(!in_explorer(&ed), "ready to type into the new file");
        assert_eq!(tree(&ed), ["▸ dir/", "  a.txt", "• new.txt", "  z.txt"]);

        // Inside the selected directory, with directories in between.
        ed.press(" E ggax/y.txt<CR>");
        assert!(ed.exists("dir/x/y.txt"));
        assert_eq!(ed.file_name(), "y.txt");

        ed.press(" EGaempty/<CR>");
        assert!(ed.path("empty").is_dir());
        ed.assert_status("Created directory empty/");
        assert_eq!(selected(&ed), "empty");

        ed.press("Gaa.txt<CR>");
        ed.assert_status("Create failed: Already exists: a.txt");
        ed.press("a../out.txt<CR>");
        ed.assert_status("Create failed");
        ed.press("a<CR>");
        ed.assert_status("Create failed: Name cannot be empty");
        assert_eq!(ed.read("a.txt"), "a\n");
    }

    ["explorer:r", "explorer-prompt:rename {text}", "explorer-prompt:rename <C-u>",
     "explorer-prompt:rename <BS>", "explorer-prompt:rename <CR>"]
    fn renaming_files_and_directories() {
        let mut ed = start();
        ed.press("r");
        ed.assert_screen("Rename 'a.txt' -> a.txt█");
        ed.press("<BS><BS><BS>md<CR>");
        assert!(ed.exists("a.md") && !ed.exists("a.txt"));
        ed.assert_status("Renamed to a.md");
        assert_eq!(selected(&ed), "a.md");
        assert_eq!(ed.file_name(), "a.md", "the open file follows");
        ed.press("<Esc>ix<Esc>:w<CR>");
        assert_eq!(ed.read("a.md"), "xa\n");
        assert!(!ed.exists("a.txt"));

        ed.press(":e dir/b.txt<CR> Eggr<C-u>folder<CR>");
        assert!(ed.exists("folder/sub/deep.txt") && !ed.exists("dir"));
        ed.press("<Esc>ix<Esc>:w<CR>");
        assert_eq!(ed.read("folder/b.txt"), "xb\n", "open files inside follow too");

        ed.press(" Er<C-u>sub<CR>");
        ed.assert_status("Rename failed: Target already exists");
        ed.press("r<C-u><CR>");
        ed.assert_status("Rename failed: Name cannot be empty");
        assert!(ed.exists("folder/b.txt"));
    }

    ["explorer:d", "explorer-prompt:delete {text}", "explorer-prompt:delete <CR>",
     "explorer-prompt:delete <BS>", "explorer-prompt:delete <C-u>"]
    fn deleting_files_and_directories() {
        let mut ed = start();
        ed.press("Gd");
        ed.assert_screen("Delete file 'z.txt'? (y/N)");
        for answer in ["", "n", "yn", "y<BS>", "yes<C-u>"] {
            ed.press(&format!("{answer}<CR>"));
            ed.assert_status("Delete cancelled");
            assert!(ed.exists("z.txt"), "after {answer}");
            ed.press("d");
        }
        ed.press("y<CR>");
        ed.assert_status("Deleted z.txt");
        assert!(!ed.exists("z.txt"));
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt"]);

        ed.press("ggd");
        ed.assert_screen("Delete directory 'dir'? (y/N)");
        ed.press("yes<CR>");
        assert!(!ed.exists("dir"));
        assert!(ed.exists("a.txt"));
    }

    ["explorer-prompt:create <Esc>", "explorer-prompt:rename <Esc>", "explorer-prompt:delete <Esc>",
     "explorer-prompt:create <BS>", "explorer-prompt:create <C-u>"]
    fn giving_up_a_prompt_changes_nothing() {
        let mut ed = start();
        let before = ed.snapshot();
        ed.press("anope<Esc>");
        ed.assert_status("Cancelled");
        ed.press("rnope<Esc>dy<Esc>");
        assert!(ed.snapshot().files == before.files);
        assert_eq!(selected(&ed), "a.txt");

        ed.press("axyz<BS><C-u>b<BS>c<CR>");
        assert!(ed.exists("c"));
        assert_eq!(tree(&ed), ["▸ dir/", "  a.txt", "• c", "  z.txt"]);
    }

    ["explorer:/", "explorer-prompt:filter {text}", "explorer-prompt:filter <BS>",
     "explorer-prompt:filter <C-u>", "explorer-prompt:filter <CR>", "explorer-prompt:filter <Esc>",
     "explorer:<Esc>"]
    fn filtering_by_name() {
        let mut ed = start();
        ed.press("/b");
        ed.assert_screen("Filter explorer: b█");
        assert_eq!(tree(&ed), ["▸ dir/sub/", "  dir/b.txt", "  dir/sub/deep.txt"]);
        ed.press(".");
        assert_eq!(tree(&ed), ["  dir/b.txt"], "while typing");
        ed.press("<BS>");
        assert_eq!(tree(&ed).len(), 3);
        ed.press("<C-u>");
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
        ed.press("DEEP<CR>");
        ed.assert_status("Explorer filter 'DEEP' (1 matches)");
        assert_eq!(tree(&ed), ["  dir/sub/deep.txt"]);
        ed.press("/<Esc>");
        assert_eq!(tree(&ed).len(), 3, "giving up clears the filter");

        ed.press("/deep<CR><Esc>");
        ed.assert_status("Explorer filter cleared");
        assert!(in_explorer(&ed));
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
        ed.press("/deep<CR>gg<CR>");
        assert_eq!(ed.file_name(), "deep.txt");
        ed.press(" E/nothing<CR>");
        ed.assert_screen("(no matches)");
    }

    ["explorer:<CR>", "explorer:l", "explorer-prompt:filter <CR>"]
    fn opening_a_directory_found_with_the_filter() {
        for key in ["<CR>", "l"] {
            let mut ed = start();
            ed.press("/sub<CR>gg");
            assert_eq!(selected(&ed), "dir/sub");
            ed.press(key);
            assert_eq!(selected(&ed), "dir/sub", "after {key}");
            let all = ["▾ dir/", "│ ▾ sub/", "│ │   deep.txt", "│   b.txt", "• a.txt", "  z.txt"];
            assert_eq!(tree(&ed), all, "the filter is gone after {key}");
        }
    }

    ["explorer-prompt:<Paste>"]
    fn pasting_into_the_prompts() {
        let mut ed = start();
        ed.press("a");
        ed.paste("pasted.txt\nignored");
        ed.press("<CR>");
        assert!(ed.exists("pasted.txt"));
        ed.press(" e e/");
        ed.paste("deep");
        assert_eq!(tree(&ed), ["  dir/sub/deep.txt"]);
        ed.press("<CR>");
        let before = ed.snapshot();
        ed.paste("dy\n");
        assert!(ed.snapshot() == before, "without a prompt a paste does nothing");
    }

    ["explorer:y", "explorer:Y"]
    fn copying_the_path() {
        let mut ed = start();
        ed.press("gglj/deep<CR>y");
        ed.assert_status("Copied path: dir/sub/deep.txt");
        assert_eq!(ed.clipboard.text().as_deref(), Some("dir/sub/deep.txt"));
        ed.press("Y");
        let path = ed.path("dir/sub/deep.txt").display().to_string();
        assert_eq!(ed.clipboard.text(), Some(path));
    }

    ["explorer:H", "explorer:."]
    fn showing_hidden_files() {
        for key in ["H", "."] {
            let mut ed = start();
            ed.press(key);
            ed.assert_status("showing hidden files");
            assert_eq!(tree(&ed), ["▸ dir/", "  .hidden", "• a.txt", "  z.txt"]);
            ed.press(key);
            ed.assert_status("hiding dotfiles");
            assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
        }
    }

    ["explorer:R"]
    fn refreshing_shows_new_files() {
        let mut ed = start();
        ed.write_elsewhere("new.txt", "");
        assert_eq!(tree(&ed).len(), 3);
        ed.press("R");
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  new.txt", "  z.txt"]);
        assert_eq!(selected(&ed), "a.txt");
    }

    ["explorer:-", "explorer:<BS>", "explorer:C"]
    fn changing_the_root() {
        for up in ["-", "<BS>"] {
            let mut ed = start();
            ed.press("ggC");
            assert!(ed.screen_lines()[0].contains(" dir/ "));
            assert_eq!(tree(&ed), ["▸ sub/", "  b.txt"]);
            ed.press("GC");
            assert_eq!(tree(&ed).len(), 2, "a file cannot be the root");
            ed.press(up);
            assert!(ed.screen_lines()[0].contains(" project/ "));
            assert_eq!(selected(&ed), "dir");
            assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
        }
    }

    ["explorer:<lt>", "explorer:>"]
    fn changing_the_width() {
        let mut ed = start();
        let width = |ed: &Editor| ed.screen_lines()[0].chars().position(|c| c == '┐').unwrap();
        let before = width(&ed);
        ed.press(">");
        assert_eq!(width(&ed), before + 4);
        ed.press("<lt><lt>");
        assert_eq!(width(&ed), before - 4);
        ed.press(&">".repeat(20));
        assert!(width(&ed) <= 50);
        ed.press(&"<lt>".repeat(20));
        assert!(width(&ed) >= 10);
    }

    ["explorer:<Esc>", "explorer:<C-l>", "explorer:<C-w>l", "explorer:<C-w><Right>", "explorer:<C-w>w"]
    fn going_back_to_the_window() {
        for key in ["<Esc>", "<C-l>", "<C-w>l", "<C-w><Right>", "<C-w>w"] {
            let mut ed = start();
            ed.press(key);
            assert!(!in_explorer(&ed) && is_open(&ed), "after {key}");
            ed.press("x");
            assert_eq!(ed.text(), "\n");
            ed.press("<C-w>h");
            assert!(in_explorer(&ed));
        }
        for key in ["<C-h>", "<C-w>h", "<C-w><Left>"] {
            let mut ed = start();
            ed.press(key);
            assert!(in_explorer(&ed), "there is nothing on the left, {key}");
        }
    }

    ["explorer:<C-h>", "explorer:<C-w>h", "explorer:<C-w><Left>", "explorer:<C-w>w",
     "set:explorer="]
    fn going_back_from_the_right_side() {
        for key in ["<C-h>", "<C-w>h", "<C-w><Left>", "<C-w>w"] {
            let mut ed = start();
            ed.press("<Esc>:set explorer=right<CR>");
            assert!(ed.screen_lines()[0].ends_with('┐'));
            ed.press("<C-w>l");
            assert!(in_explorer(&ed));
            ed.press(key);
            assert!(!in_explorer(&ed) && is_open(&ed), "after {key}");
        }
        for key in ["<C-l>", "<C-w>l", "<C-w><Right>"] {
            let mut ed = start();
            ed.press("<Esc>:set explorer=right<CR><C-w>l");
            ed.press(key);
            assert!(in_explorer(&ed), "there is nothing on the right, {key}");
        }
    }

    ["explorer:<C-l>", "explorer:<C-h>"]
    fn going_back_goes_to_the_window_beside_the_explorer() {
        for (position, key, window) in [("left", "<C-l>", "a.txt"), ("right", "<C-h>", "z.txt")] {
            let mut ed = start();
            ed.press(&format!("Gv:set explorer={position}<CR> e e"));
            ed.press(key);
            assert_eq!(ed.file_name(), window);
        }
    }

    ["explorer:q", "explorer:<C-w>q", "explorer:<C-w>c"]
    fn closing_the_explorer() {
        for key in ["q", "<C-w>q", "<C-w>c"] {
            let mut ed = start();
            ed.press(key);
            assert!(!is_open(&ed) && !in_explorer(&ed), "after {key}");
            assert!(!ed.app.should_quit);
        }
    }

    ["explorer:?"]
    fn asking_for_help() {
        let mut ed = start();
        ed.press("?");
        ed.assert_screen("Velix Help");
        ed.press("<Esc>");
        ed.assert_not_on_screen("Velix Help");
        assert!(in_explorer(&ed));
    }

    ["explorer::"]
    fn typing_a_command() {
        let mut ed = start();
        ed.press(":2<BS>e z.txt<CR>");
        assert_eq!(ed.file_name(), "z.txt");
        ed.press(" e e:q<CR>");
        assert!(ed.app.should_quit);
    }

    ["normal:<Space>e", "normal:<Space>E", "visual:<Space>e"]
    fn opening_the_explorer() {
        let mut ed = project().open("dir/sub/deep.txt", "deep\n").start();
        ed.press(" e");
        assert_eq!(selected(&ed), "dir/sub/deep.txt");
        assert_eq!(tree(&ed)[..3], ["▾ dir/", "│ ▾ sub/", "│ │ • deep.txt"]);
        ed.press("<Esc> e");
        assert!(!is_open(&ed), "<Space>e closes it");

        ed.press(" e:e z.txt<CR> E");
        assert_eq!(selected(&ed), "z.txt", "<Space>E goes to the active file");
        ed.press("gg<Esc> E");
        assert_eq!(selected(&ed), "z.txt");
        assert!(in_explorer(&ed));

        ed.press("q");
        ed.press("v e");
        assert!(in_explorer(&ed));
    }

    ["normal:<C-w>h"]
    fn unsaved_files_are_marked() {
        let mut ed = start();
        ed.press("<Esc>x<C-w>h");
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt [+]", "  z.txt"]);
        ed.press("<C-w>l:w<CR>");
        assert_eq!(tree(&ed), ["▸ dir/", "• a.txt", "  z.txt"]);
    }
}
