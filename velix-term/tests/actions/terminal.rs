//! The real program in a real (pseudo) terminal: its command line, its event loop, and what it
//! does to the terminal. What the editor does with the keys is checked by the other modules.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::harness::{ex_actions, record};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Project {
    pub temp: TempDir,
    pub program: PathBuf,
    /// Keeps `velix` away from the files of the user, and from GitHub.
    pub environment: BTreeMap<&'static str, PathBuf>,
}

impl Project {
    /// A directory with these files, and a config that keeps the user's clipboard out of it.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let environment = BTreeMap::from([
            ("HOME", temp.path().into()),
            ("XDG_CONFIG_HOME", temp.path().join("config")),
            ("XDG_CACHE_HOME", temp.path().join("cache")),
            ("VELIX_NO_UPDATE_CHECK", "1".into()),
            // Without it no installed language server is found, and no `curl` or `cargo`.
            ("PATH", PathBuf::new()),
        ]);
        let project = Self { temp, program: env!("CARGO_BIN_EXE_velix").into(), environment };
        fs::create_dir_all(project.config().parent().unwrap()).unwrap();
        fs::write(project.config(), "clipboard = \"\"\n").unwrap();
        fs::create_dir(project.path("")).unwrap();
        for (name, content) in files {
            fs::create_dir_all(project.path(name).parent().unwrap()).unwrap();
            fs::write(project.path(name), content).unwrap();
        }
        project
    }

    pub fn config(&self) -> PathBuf {
        self.temp.path().join("config/velix/config.toml")
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.temp.path().join("project").join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    /// Run `velix` with these arguments. `action` is its name in the catalog.
    pub fn run(&self, action: &str, args: &[&str]) -> Terminal {
        record(format!("shell:{action}"));
        let size = PtySize { rows: 24, cols: 100, pixel_width: 0, pixel_height: 0 };
        let pty = native_pty_system().openpty(size).unwrap();
        let mut command = CommandBuilder::new(&self.program);
        command.args(args);
        command.cwd(self.path(""));
        command.env("TERM", "xterm-256color");
        for (name, value) in &self.environment {
            command.env(name, value);
        }
        let child = pty.slave.spawn_command(command).unwrap();
        drop(pty.slave);

        let output = Arc::new(Mutex::new(Output {
            bytes: Vec::new(),
            parser: vt100::Parser::new(24, 100, 0),
        }));
        let mut reader = pty.master.try_clone_reader().unwrap();
        let sink = output.clone();
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(n @ 1..) = reader.read(&mut chunk) {
                let mut output = sink.lock().unwrap();
                output.bytes.extend(&chunk[..n]);
                output.parser.process(&chunk[..n]);
            }
        });
        let input = pty.master.take_writer().unwrap();
        Terminal { master: pty.master, child, input, output }
    }

    /// Run `velix` with a flag that only prints something, and return that.
    pub fn print(&self, action: &str, args: &[&str]) -> String {
        let output = self.output(action, args);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    pub fn output(&self, action: &str, args: &[&str]) -> std::process::Output {
        record(format!("shell:{action}"));
        std::process::Command::new(&self.program)
            .args(args)
            .current_dir(self.path(""))
            .envs(&self.environment)
            .output()
            .unwrap()
    }
}

struct Output {
    bytes: Vec<u8>,
    parser: vt100::Parser,
}

pub struct Terminal {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    input: Box<dyn Write + Send>,
    output: Arc<Mutex<Output>>,
}

impl Terminal {
    pub fn send(&mut self, bytes: &str) {
        self.input.write_all(bytes.as_bytes()).unwrap();
        self.input.flush().unwrap();
    }

    /// Run an Ex command.
    pub fn command(&mut self, line: &str) {
        ex_actions(line).into_iter().for_each(record);
        self.send(&format!(":{line}\r"));
    }

    /// Leave Insert mode. A key right behind the escape character would arrive as Alt and that
    /// key, so give the editor time to see the end of it.
    #[track_caller]
    fn escape(&mut self) {
        self.wait_for_text("INSERT");
        self.send("\x1b");
        self.wait_for_text("NORMAL");
    }

    #[track_caller]
    fn wait_for(&mut self, what: &str, done: impl Fn(&vt100::Screen) -> bool) {
        let start = Instant::now();
        loop {
            let output = self.output.lock().unwrap();
            if done(output.parser.screen()) {
                return;
            }
            if start.elapsed() > TIMEOUT {
                panic!("no {what} on the screen:\n{}", output.parser.screen().contents());
            }
            drop(output);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    pub fn wait_for_text(&mut self, text: &str) {
        self.wait_for(text, |screen| screen.contents().contains(text));
    }

    /// Wait until the program has sent this sequence more often than `before` times.
    #[track_caller]
    fn wait_for_sequence(&mut self, sequence: &str, before: usize) {
        let start = Instant::now();
        while self.count(sequence) <= before {
            assert!(start.elapsed() < TIMEOUT, "no {sequence:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn count(&self, sequence: &str) -> usize {
        let output = self.output.lock().unwrap();
        String::from_utf8_lossy(&output.bytes).matches(sequence).count()
    }

    pub fn exit_code(&mut self) -> u32 {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.exit_code();
            }
            if start.elapsed() > TIMEOUT {
                let output = self.output.lock().unwrap();
                panic!("still running:\n{}", output.parser.screen().contents());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

crate::scenarios! {
    ["shell:velix"]
    fn without_arguments_it_welcomes_the_user() {
        let project = Project::new(&[]);
        let mut term = project.run("velix", &[]);
        term.wait_for_text("Vim modal editing, powered by a Helix engine");
        term.wait_for_text("[No Name]");
        term.send("ihello");
        term.escape();
        term.send(":w new.txt\r");
        term.wait_for_text("Written");
        assert_eq!(project.read("new.txt").trim_end(), "hello");
        term.send(":q\r");
        assert_eq!(term.exit_code(), 0);
    }

    ["shell:velix {file}"]
    fn it_edits_a_file_and_leaves_the_terminal_as_it_was() {
        let project = Project::new(&[("a.txt", "one\ntwo\n")]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("two");
        term.wait_for("alternate screen", |screen| screen.alternate_screen() && screen.bracketed_paste());
        term.send("jdd:wq\r");
        assert_eq!(term.exit_code(), 0);
        assert_eq!(project.read("a.txt"), "one\n");
        term.wait_for("restored terminal", |screen| {
            !screen.alternate_screen() && !screen.bracketed_paste() && !screen.hide_cursor()
        });
        assert!(term.count("\x1b[0 q") > 0, "the shape of the cursor is reset");
    }

    ["shell:velix {files}"]
    fn it_opens_several_files() {
        let project = Project::new(&[("a.txt", "one\n"), ("b.txt", "two\n")]);
        let mut term = project.run("velix {files}", &["a.txt", "b.txt"]);
        term.wait_for_text("one");
        term.send(":bn\r");
        term.wait_for_text("two");
    }

    ["shell:velix {new file}"]
    fn a_new_file_is_created_when_it_is_written() {
        let project = Project::new(&[]);
        let mut term = project.run("velix {new file}", &["new.txt"]);
        term.wait_for_text("new.txt");
        assert!(!project.path("new.txt").exists());
        term.send("ihi");
        term.escape();
        term.send(":x\r");
        assert_eq!(term.exit_code(), 0);
        assert_eq!(project.read("new.txt").trim_end(), "hi");
    }

    ["shell:velix {directory}"]
    fn a_directory_opens_in_the_explorer() {
        let project = Project::new(&[("dir/a.txt", "one\n")]);
        let mut term = project.run("velix {directory}", &["dir"]);
        term.wait_for_text("EXPLORER");
        term.wait_for_text("dir/");
        term.send("\r");
        term.wait_for_text("one");
    }

    ["shell:velix -h", "shell:velix --help", "shell:velix -v", "shell:velix --version"]
    fn it_prints_help_and_version() {
        let project = Project::new(&[]);
        for flag in ["-h", "--help"] {
            let printed = project.print(&format!("velix {flag}"), &[flag]);
            for text in ["USAGE", "--init-config", "--version"] {
                assert!(printed.contains(text), "{printed}");
            }
        }
        for flag in ["-v", "--version"] {
            let printed = project.print(&format!("velix {flag}"), &[flag]);
            assert_eq!(printed.trim(), concat!("velix ", env!("CARGO_PKG_VERSION")));
        }
    }

    ["shell:velix --init-config"]
    fn it_creates_a_config_file_but_never_replaces_one() {
        let project = Project::new(&[]);
        let printed = project.print("velix --init-config", &["--init-config"]);
        assert!(printed.contains("Config already exists"), "{printed}");
        assert_eq!(fs::read_to_string(project.config()).unwrap(), "clipboard = \"\"\n");

        fs::remove_file(project.config()).unwrap();
        let printed = project.print("velix --init-config", &["--init-config"]);
        assert!(printed.contains("Created default config"), "{printed}");
        assert!(fs::read_to_string(project.config()).unwrap().contains("theme = \"monochrome\""));
    }

    ["shell:velix {file}"]
    fn the_first_start_creates_the_config_file() {
        let project = Project::new(&[("a.txt", "one\n")]);
        fs::remove_file(project.config()).unwrap();
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        assert!(project.config().exists());
    }

    ["shell:velix {file}"]
    fn it_understands_the_keys_of_a_terminal() {
        let project = Project::new(&[("a.txt", "one\ntwo\nthree\n")]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("three");
        for (bytes, position) in [
            ("\x1b[B", "Ln 2, Col 1"),
            ("\x1b[C", "Ln 2, Col 2"),
            ("\x1b[A", "Ln 1, Col 2"),
            ("\x1b[D", "Ln 1, Col 1"),
            ("\x1b[F", "Ln 1, Col 3"),
            ("\x1b[H", "Ln 1, Col 1"),
            ("\x1b[6~", "Ln 3, Col 1"),
            ("\x1b[5~", "Ln 1, Col 1"),
            ("\x04", "Ln 3, Col 1"),
            ("\x15", "Ln 1, Col 1"),
        ] {
            term.send(bytes);
            term.wait_for_text(position);
        }
        term.send("\x1bj");
        term.wait_for_text("2 cursors");
        term.send("\x1b");
        term.wait_for("one cursor", |screen| !screen.contents().contains("cursors"));
        term.send("\x17v");
        term.wait_for("two windows", |screen| screen.contents().matches("a.txt").count() >= 3);
        term.send("ggiab\x7fc\td\x08\x1b[3~\r");
        term.escape();
        term.send(":wqa\r");
        assert_eq!(term.exit_code(), 0);
        // Backspace, Tab, Ctrl-H, Delete and Enter.
        let text = project.read("a.txt");
        let (first, rest) = text.split_once('\n').unwrap();
        assert_eq!((first.trim_end(), rest.trim_start()), ("ac", "ne\ntwo\nthree\n"));
    }

    ["shell:velix {file}"]
    fn the_cursor_shows_the_mode() {
        let project = Project::new(&[("a.txt", "one\n")]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("NORMAL");
        term.send("i");
        term.wait_for_text("INSERT");
        term.wait_for_sequence("\x1b[6 q", 0);
        let blocks = term.count("\x1b[2 q");
        term.send("\x1b");
        term.wait_for_sequence("\x1b[2 q", blocks);
        term.send("R");
        term.wait_for_sequence("\x1b[4 q", 0);
    }

    ["shell:velix {file}"]
    fn a_paste_is_not_typed() {
        let project = Project::new(&[("a.txt", "one\n")]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        term.send("\x1b[200~dd:q!\rx\x1b[201~");
        term.wait_for_text("dd:q!");
        term.send(":wq\r");
        assert_eq!(term.exit_code(), 0);
        assert_eq!(project.read("a.txt"), "dd:q!\nxone\n");
    }

    ["shell:velix {file}"]
    fn ctrl_c_reaches_a_macro_that_never_ends() {
        let project = Project::new(&[("a.txt", "one\n")]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        term.send("qaqqaix");
        term.escape();
        term.send("@aq@a");
        term.wait_for_text("xxxxxxxxxx");
        term.send("\x03");
        term.wait_for_text("Macro interrupted");
        term.send(":q!\r");
        assert_eq!(term.exit_code(), 0);
    }

    ["shell:velix {file}"]
    fn it_notices_that_a_file_changed() {
        let project = Project::new(&[("a.txt", "one\n")]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        fs::write(project.path("a.txt"), "changed\n").unwrap();
        term.wait_for_text("changed");
        term.wait_for_text("Reloaded a.txt");
        fs::remove_file(project.path("a.txt")).unwrap();
        term.wait_for_text("was deleted on disk");
    }

    ["shell:velix {file}"]
    fn it_follows_the_size_of_the_terminal() {
        let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
        let project = Project::new(&[("a.txt", &text)]);
        let mut term = project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("line 22");
        term.output.lock().unwrap().parser.set_size(40, 100);
        term.master.resize(PtySize { rows: 40, cols: 100, pixel_width: 0, pixel_height: 0 }).unwrap();
        term.wait_for_text("line 38");
    }
}
