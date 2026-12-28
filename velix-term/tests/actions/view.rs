//! Scrolling and windows.

use crate::harness::{Editor, Setup};
use velix_vim::Mode;

/// 100 lines in a window that shows 28.
fn long() -> Editor {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    Setup::new().open("a.txt", &text).size(100, 30).start()
}

/// The numbers of the first and last line on the screen.
fn visible(ed: &Editor) -> (usize, usize) {
    let shown: Vec<usize> = ed
        .screen_lines()
        .iter()
        .filter_map(|row| row.split_once("line ")?.1.split_whitespace().next()?.parse().ok())
        .collect();
    (shown[0], *shown.last().unwrap())
}

fn split() -> Editor {
    let mut ed = Setup::new().open("a.txt", "aaa\n").open("b.txt", "bbb\n").start();
    ed.press("<C-w>v:e b.txt<CR>");
    assert_eq!(ed.windows(), ["a.txt", "b.txt"]);
    assert_eq!(ed.file_name(), "b.txt");
    ed
}

crate::scenarios! {
    ["normal:<C-d>", "normal:<C-u>"]
    fn ctrl_d_and_ctrl_u_scroll_half_a_window() {
        let mut ed = long();
        ed.press("50Gzz");
        let (top, _) = visible(&ed);
        ed.press("<C-d>");
        assert_eq!(ed.cursor(), (64, 1));
        assert_eq!(visible(&ed).0, top + 14);
        ed.press("<C-u>");
        assert_eq!(ed.cursor(), (50, 1));
        assert_eq!(visible(&ed).0, top);
        ed.press("<C-u><C-u><C-u><C-u>");
        assert_eq!(ed.cursor(), (1, 1));
        assert_eq!(visible(&ed), (1, 28));
    }

    ["normal:<C-f>", "normal:<C-b>"]
    fn ctrl_f_and_ctrl_b_scroll_a_window() {
        let mut ed = long();
        ed.press("50Gzz");
        let (top, _) = visible(&ed);
        ed.press("<C-f>");
        assert_eq!(ed.cursor(), (78, 1));
        assert_eq!(visible(&ed).0, top + 28);
        ed.press("<C-b>");
        assert_eq!(ed.cursor(), (50, 1));
        assert_eq!(visible(&ed).0, top);
        ed.press("<C-f><C-f><C-f>");
        assert_eq!(ed.cursor(), (100, 1));
        assert_eq!(visible(&ed).1, 100);
    }

    ["normal:<PageDown>", "normal:<PageUp>"]
    fn the_page_keys_scroll_a_window() {
        let mut ed = long();
        ed.press("50G<PageDown>");
        assert_eq!(ed.cursor(), (78, 1));
        ed.press("<PageUp>");
        assert_eq!(ed.cursor(), (50, 1));
    }

    ["normal:<C-e>", "normal:<C-y>"]
    fn ctrl_e_and_ctrl_y_scroll_without_moving_the_cursor() {
        let mut ed = long();
        ed.press("50Gzz");
        let (top, _) = visible(&ed);
        ed.press("<C-e>");
        assert_eq!((ed.cursor(), visible(&ed).0), ((50, 1), top + 1));
        ed.press("3<C-y>");
        assert_eq!((ed.cursor(), visible(&ed).0), ((50, 1), top - 2));
    }

    ["normal:<C-e>", "normal:<C-y>"]
    fn ctrl_e_and_ctrl_y_keep_the_cursor_on_the_screen() {
        let mut ed = long();
        // Five lines stay visible above and below the cursor (scrolloff).
        ed.press("50Gzz30<C-e>");
        assert_eq!(ed.cursor().0, visible(&ed).0 + 5);
        ed.press("50Gzz30<C-y>");
        assert_eq!(ed.cursor().0, visible(&ed).1 - 5);
        // With more lines than fit, the cursor stays in the middle.
        ed.press(":set scrolloff=99<CR>50Gzz");
        let (before, _) = visible(&ed);
        ed.press("10<C-e>");
        let (top, bottom) = visible(&ed);
        assert_eq!(top, before + 10);
        assert!((top + bottom).abs_diff(2 * ed.cursor().0) <= 1, "{:?} in {top} to {bottom}", ed.cursor());
    }

    ["normal:zz", "normal:zt", "normal:zb"]
    fn z_puts_the_cursor_line_in_the_middle_at_the_top_or_at_the_bottom() {
        let mut ed = long();
        ed.press("50Gzz");
        assert_eq!((ed.cursor(), visible(&ed)), ((50, 1), (36, 63)));
        ed.press("zt");
        assert_eq!((ed.cursor(), visible(&ed)), ((50, 1), (45, 72)));
        ed.press("zb");
        assert_eq!((ed.cursor(), visible(&ed)), ((50, 1), (28, 55)));
    }

    ["normal:<C-w>v"]
    fn ctrl_w_v_splits_side_by_side() {
        let mut ed = Setup::new().open("a.txt", "aaa\n").start();
        ed.press("<C-w>v");
        assert_eq!(ed.windows(), ["a.txt", "a.txt"]);
        assert_eq!(ed.screen_lines()[1].matches("aaa").count(), 2);
    }

    ["normal:<C-w>s"]
    fn ctrl_w_s_splits_one_above_the_other() {
        let mut ed = Setup::new().open("a.txt", "aaa\n").start();
        ed.press("<C-w>s");
        assert_eq!(ed.windows(), ["a.txt", "a.txt"]);
        assert_eq!(ed.screen_lines()[1].matches("aaa").count(), 1);
        assert_eq!(ed.screen().matches("aaa").count(), 2);
    }

    ["normal:<C-w>v"]
    fn split_windows_scroll_on_their_own() {
        let mut ed = long();
        ed.press("<C-w>v50Gzz");
        let row = ed.screen_lines()[1].clone();
        assert_eq!(row.matches("line ").count(), 2, "{row}");
        ed.press("G");
        ed.assert_screen("line 100");
    }

    ["normal:<C-w>s", "normal:zb"]
    fn the_cursor_is_never_hidden_behind_the_border_of_a_window() {
        let mut ed = long();
        ed.press(":set scrolloff=0<CR><C-w>s50Gzb");
        ed.assert_screen("line 50 ");
        ed.press("ggzt99Gzb");
        ed.assert_screen("line 99 ");
        for _ in 0..98 {
            ed.press("k");
            let line = format!("line {} ", ed.cursor().0);
            ed.assert_screen(&line);
        }
    }

    ["normal:<C-w>h", "normal:<C-w>l"]
    fn ctrl_w_h_and_l_go_to_the_window_beside() {
        let mut ed = split();
        ed.press("<C-w>h");
        assert_eq!(ed.file_name(), "a.txt");
        ed.press("<C-w>h");
        assert_eq!(ed.file_name(), "a.txt");
        ed.press("<C-w>l");
        assert_eq!(ed.file_name(), "b.txt");
        ed.press("<C-w>l");
        assert_eq!(ed.file_name(), "b.txt");
    }

    ["normal:<C-w>j", "normal:<C-w>k"]
    fn ctrl_w_j_and_k_go_to_the_window_below_and_above() {
        let mut ed = Setup::new().open("a.txt", "").open("b.txt", "").start();
        ed.press("<C-w>s:e b.txt<CR><C-w>k");
        assert_eq!(ed.file_name(), "a.txt");
        ed.press("<C-w>j");
        assert_eq!(ed.file_name(), "b.txt");
    }

    ["normal:<C-w>w"]
    fn ctrl_w_w_goes_through_all_windows() {
        let mut ed = split();
        ed.press("<C-w>v:e c.txt<CR>");
        assert_eq!(ed.windows(), ["a.txt", "b.txt", "c.txt"]);
        let mut seen = Vec::new();
        for _ in 0..4 {
            ed.press("<C-w>w");
            seen.push(ed.file_name());
        }
        assert_eq!(seen, ["a.txt", "b.txt", "c.txt", "a.txt"]);
    }

    ["normal:<C-w>w", "normal:<Space>e", "explorer:<C-w>w"]
    fn ctrl_w_w_also_goes_through_the_explorer() {
        for position in ["left", "right"] {
            let mut ed = split();
            ed.press(&format!(":set explorer={position}<CR>"));
            ed.press(" e<Esc>");
            let mut seen = Vec::new();
            for _ in 0..6 {
                ed.press("<C-w>w");
                let explorer = ed.app.explorer_focused;
                seen.push(if explorer { "explorer".into() } else { ed.file_name() });
            }
            assert_eq!(
                seen,
                ["explorer", "a.txt", "b.txt", "explorer", "a.txt", "b.txt"],
                "explorer on the {position}"
            );
        }
    }

    ["normal:<C-w>q", "normal:<C-w>c"]
    fn ctrl_w_q_and_c_close_the_window() {
        for key in ["<C-w>q", "<C-w>c"] {
            let mut ed = split();
            ed.press(key);
            assert_eq!(ed.windows(), ["a.txt"]);
            assert!(!ed.app.should_quit);
        }
        let mut ed = split();
        ed.press("<C-w>h<C-w>q<C-w>c");
        assert!(ed.app.should_quit, "closing the last window quits");
    }

    ["normal:<C-w>q"]
    fn ctrl_w_q_does_not_quit_with_unsaved_changes() {
        let mut ed = Editor::new("|abc");
        ed.press("x<C-w>q");
        assert!(!ed.app.should_quit);
        ed.assert_status("Unsaved changes");
    }

    ["outside:resize"]
    fn the_editor_follows_the_size_of_the_terminal() {
        let mut ed = long();
        ed.press("G");
        ed.resize(60, 12);
        assert_eq!(visible(&ed).1, 100);
        assert!(ed.status_line().contains("NORMAL"));
        ed.press("gg");
        assert_eq!(visible(&ed), (1, 10));
        ed.resize(100, 40);
        assert_eq!(visible(&ed), (1, 38));
    }

    ["outside:resize"]
    fn no_size_is_too_small() {
        for keys in ["", " ", " ?", " f", " e", " ea", "<C-w>v<C-w>s", "ix", ":w", "/x"] {
            let mut ed = long();
            ed.press(keys);
            for (width, height) in [(80, 24), (30, 8), (10, 4), (3, 3), (1, 1), (0, 0), (100, 30)] {
                ed.resize(width, height);
            }
            assert_ne!(ed.screen().trim(), "", "after {keys}");
            ed.press("<Esc><Esc>");
            assert_eq!(ed.mode(), Mode::Normal);
        }
    }
}
