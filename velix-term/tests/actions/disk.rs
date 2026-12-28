//! Files that other programs change or delete while they are open.

use crate::harness::{Editor, Setup};

crate::scenarios! {
    ["outside:file changed"]
    fn a_changed_file_is_loaded_again() {
        let mut ed = Editor::new("a\n|b\nc\n");
        ed.write_elsewhere("a.txt", "a\nb\nc\nd\n");
        ed.poll_disk();
        assert_eq!(ed.state(), "a\n|b\nc\nd\n");
        ed.assert_status("Reloaded a.txt");
        ed.press("u");
        assert_eq!(ed.text(), "a\nb\nc\n", "loading can be undone");
    }

    ["outside:file changed", "ex:w", "ex:w!", "ex:e!"]
    fn unsaved_changes_are_kept_when_the_file_changes() {
        for (command, file, buffer) in [(":w!", "bc\n", "bc\n"), (":e!", "new\n", "new\n")] {
            let mut ed = Editor::new("|abc\n");
            ed.press("x");
            ed.write_elsewhere("a.txt", "new\n");
            ed.poll_disk();
            assert_eq!(ed.text(), "bc\n");
            assert!(ed.status_line().contains("[disk changed]"));
            ed.press(":w<CR>");
            ed.assert_status("changed on disk (:w! to overwrite, :e! to load it)");
            assert_eq!(ed.read("a.txt"), "new\n");
            ed.press(&format!("{command}<CR>"));
            assert_eq!((ed.read("a.txt"), ed.text()), (file.into(), buffer.into()));
            assert!(!ed.status_line().contains("[disk changed]"));
        }
        // `:w` notices the change even if the periodic check has not yet.
        let mut ed = Editor::new("|abc\n");
        ed.press("x");
        ed.write_elsewhere("a.txt", "new\n");
        ed.press(":w<CR>:e!<CR>x:w!<CR>");
        assert_eq!(ed.read("a.txt"), "ew\n");
    }

    ["outside:file changed", "ex:wa", "ex:wqa"]
    fn wa_and_wqa_do_not_overwrite_a_changed_file() {
        for command in ["wa", "wqa"] {
            let mut ed = Setup::new().open("a.txt", "a\n").open("b.txt", "b\n").start();
            ed.press("ix<Esc>:bn<CR>iy<Esc>");
            ed.write_elsewhere("a.txt", "new\n");
            ed.press(&format!(":{command}<CR>"));
            ed.assert_status("a.txt changed on disk");
            assert!(!ed.app.should_quit);
            assert_eq!((ed.read("a.txt"), ed.read("b.txt")), ("new\n".into(), "yb\n".into()));
        }
    }

    ["outside:file changed", "normal:i"]
    fn a_file_is_not_loaded_in_the_middle_of_typing() {
        let mut ed = Editor::new("|abc\n");
        ed.press("i");
        ed.write_elsewhere("a.txt", "new\n");
        ed.poll_disk();
        assert_eq!(ed.text(), "abc\n");
        ed.press("<Esc>");
        ed.poll_disk();
        assert_eq!(ed.text(), "new\n");
    }

    ["outside:file deleted", "ex:w"]
    fn a_deleted_file_can_be_written_again() {
        let mut ed = Editor::new("|abc\n");
        ed.delete_elsewhere("a.txt");
        ed.poll_disk();
        ed.assert_status("a.txt was deleted on disk");
        assert!(ed.status_line().contains("[deleted]"));
        ed.press(":w<CR>");
        assert_eq!(ed.read("a.txt"), "abc\n");
        assert!(!ed.status_line().contains("[deleted]"));
    }
}
