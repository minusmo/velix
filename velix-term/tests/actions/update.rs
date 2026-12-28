//! Looking for a new release and installing it. A copy of the real program runs with stand-ins for
//! `curl`, `git` and `cargo`, so nothing is downloaded and only the copy is ever replaced.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::terminal::Project;
use serde_json::json;
use velix_term::updater::{current_target_triple, CURRENT_VERSION};

/// Serves the files in `server/` by the last part of their address.
const CURL: &str = r#"#!/bin/sh
root="${0%/*/*}"
while [ $# -gt 1 ]; do
    [ "$1" = -o ] && out="$2"
    shift
done
echo "curl ${1##*/}" >> "$root/log"
file="$root/server/${1##*/}"
[ -f "$file" ] || { echo "not found" >&2; exit 22; }
/bin/cat "$file" > "${out:-/dev/stdout}"
"#;
const GIT: &str = "#!/bin/sh\nexit 1\n";
const CARGO: &str = "#!/bin/sh\necho \"cargo $*\" >> \"${0%/*/*}/log\"\n";

const RELEASES: &str = "releases?per_page=20";
const CHECKSUMS: &str = "SHA256SUMS.txt";
const NEW: &str = "v99.0.0";
const OLD: &str = "v0.0.1";

struct GitHub {
    project: Project,
}

impl GitHub {
    /// The latest release is `tag`. It has a program for this computer that only knows its version.
    fn new(tag: &str) -> Self {
        let mut project = Project::new(&[("a.txt", "one\n")]);
        let root = project.temp.path().to_path_buf();
        for dir in ["bin", "tools", "server", "tmp"] {
            fs::create_dir(root.join(dir)).unwrap();
        }
        let installed = root.join("bin/velix");
        fs::copy(&project.program, &installed).unwrap();
        project.program = installed;
        for (name, script) in [("curl", CURL), ("git", GIT), ("cargo", CARGO)] {
            write_program(&root.join("tools").join(name), script);
        }
        // `tar` and `shasum` are the real ones.
        let path = format!("{}:/usr/bin:/bin", root.join("tools").display());
        project.environment.insert("PATH", path.into());
        project.environment.insert("TMPDIR", root.join("tmp"));

        let github = Self { project };
        let version = tag.trim_start_matches('v');
        github.serve_program(tag, &format!("#!/bin/sh\necho velix {version}\n"));
        github.publish(tag, &[&archive(tag), CHECKSUMS]);
        github
    }

    fn root(&self) -> &Path {
        self.project.temp.path()
    }

    fn server(&self, name: &str) -> PathBuf {
        self.root().join("server").join(name)
    }

    /// Make `tag` the only release, with these files.
    fn publish(&self, tag: &str, assets: &[&str]) {
        let assets: Vec<_> = assets
            .iter()
            .map(|name| json!({ "name": name, "browser_download_url": format!("https://example.com/{name}") }))
            .collect();
        let releases = json!([{ "tag_name": tag, "html_url": "https://example.com/notes", "assets": assets }]);
        fs::write(self.server(RELEASES), releases.to_string()).unwrap();
    }

    /// Pack `script` as the program of the release, and write its checksum.
    fn serve_program(&self, tag: &str, script: &str) {
        let archive = archive(tag);
        write_program(&self.root().join("tmp/velix"), script);
        let pack = format!(
            "tar -czf 'server/{archive}' -C tmp velix && cd server && \
             (sha256sum '{archive}' || shasum -a 256 '{archive}') > {CHECKSUMS}"
        );
        let status = Command::new("sh").args(["-c", &pack]).current_dir(self.root()).status().unwrap();
        assert!(status.success());
    }

    fn configure(&self, update: &str) {
        fs::write(self.project.config(), format!("clipboard = \"\"\n[update]\n{update}\n")).unwrap();
    }

    /// Let the editor look for a new release when it starts.
    fn check_at_start(mut self) -> Self {
        self.project.environment.remove("VELIX_NO_UPDATE_CHECK");
        self
    }

    /// The version of the installed program.
    fn installed(&self) -> String {
        let output = Command::new(&self.project.program).arg("--version").output().unwrap();
        String::from_utf8(output.stdout).unwrap().trim().replace("velix ", "v")
    }

    /// The programs that were run, with what they were asked for.
    fn log(&self) -> Vec<String> {
        let log = fs::read_to_string(self.root().join("log")).unwrap_or_default();
        log.lines().map(String::from).collect()
    }
}

fn write_program(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn archive(tag: &str) -> String {
    format!("velix-{tag}-{}.tar.gz", current_target_triple().expect("a platform with releases"))
}

fn current() -> String {
    format!("v{CURRENT_VERSION}")
}

fn cargo_install(tag: &str) -> String {
    format!(
        "cargo install --locked --force --git https://github.com/minusmo/velix --tag {tag} velix-term"
    )
}

crate::scenarios! {
    ["shell:velix --check-update"]
    fn check_update_only_tells_about_a_new_release() {
        let github = GitHub::new(NEW);
        let printed = github.project.print("velix --check-update", &["--check-update"]);
        for text in ["Update available: v99.0.0", "https://example.com/notes", "prebuilt binary", "velix --update"] {
            assert!(printed.contains(text), "{printed}");
        }
        assert_eq!(github.installed(), current());
        assert_eq!(github.log(), [format!("curl {RELEASES}")]);

        for tag in [OLD, &current()] {
            github.publish(tag, &[]);
            let printed = github.project.print("velix --check-update", &["--check-update"]);
            assert!(printed.contains("Velix is up to date"), "{printed}");
        }
    }

    ["shell:velix --check-update"]
    fn prereleases_can_be_left_out() {
        let github = GitHub::new(NEW);
        github.publish("v99.0.0-beta.1", &[]);
        for (include, expected) in [(true, "Update available: v99.0.0-beta.1"), (false, "up to date")] {
            github.configure(&format!("include_prerelease = {include}"));
            let printed = github.project.print("velix --check-update", &["--check-update"]);
            assert!(printed.contains(expected), "{printed}");
        }
    }

    ["shell:velix --check-update", "shell:velix --update"]
    fn without_a_connection_the_command_line_fails() {
        let github = GitHub::new(NEW);
        fs::remove_file(github.server(RELEASES)).unwrap();
        for flag in ["--check-update", "--update"] {
            let output = github.project.output(&format!("velix {flag}"), &[flag]);
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("curl failed"), "{output:?}");
        }
        assert_eq!(github.installed(), current());
    }

    ["shell:velix --update"]
    fn update_replaces_the_program() {
        let github = GitHub::new(NEW);
        let printed = github.project.print("velix --update", &["--update"]);
        assert!(printed.contains("Successfully updated velix to v99.0.0 via prebuilt binary"), "{printed}");
        assert_eq!(github.installed(), NEW);
        assert!(!github.log().contains(&cargo_install(NEW)));
        let left: Vec<_> = fs::read_dir(github.root().join("bin")).unwrap().collect();
        assert_eq!(left.len(), 1, "nothing else is left beside the program: {left:?}");
    }

    ["shell:velix --update", "shell:velix --update --force"]
    fn only_force_installs_a_release_that_is_not_newer() {
        let github = GitHub::new(OLD);
        let printed = github.project.print("velix --update", &["--update"]);
        assert!(printed.contains("already up to date"), "{printed}");
        assert_eq!(github.installed(), current());
        let printed = github.project.print("velix --update --force", &["--update", "--force"]);
        assert!(printed.contains("Forcing reinstall of v0.0.1"), "{printed}");
        assert_eq!(github.installed(), OLD);
    }

    ["shell:velix --update"]
    fn a_download_with_a_wrong_checksum_is_not_installed() {
        let github = GitHub::new(NEW);
        fs::write(github.server(CHECKSUMS), format!("{}  {}\n", "0".repeat(64), archive(NEW))).unwrap();
        let output = github.project.output("velix --update", &["--update"]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("SHA-256 mismatch"), "{output:?}");
        assert_eq!(github.installed(), current());
        assert!(!github.log().contains(&cargo_install(NEW)));
    }

    ["shell:velix --update"]
    fn without_a_working_program_it_is_built_with_cargo() {
        let no_program = GitHub::new(NEW);
        no_program.publish(NEW, &[]);
        let broken = GitHub::new(NEW);
        broken.serve_program(NEW, "#!/bin/sh\nexit 1\n");
        for (github, reason) in [(no_program, "no prebuilt binary"), (broken, "failed self-check")] {
            let printed = github.project.print("velix --update", &["--update"]);
            assert!(printed.contains(reason), "{printed}");
            assert!(printed.contains("Successfully updated velix to v99.0.0 via `cargo install`"), "{printed}");
            assert_eq!(github.log().last(), Some(&cargo_install(NEW)));
            assert_eq!(github.installed(), current(), "cargo would have replaced it");
        }
    }

    ["ex:checkupdate", "ex:CheckUpdate", "ex:check-update", "ex:selfupdate {arg}"]
    fn checkupdate_only_tells_about_a_new_release() {
        let github = GitHub::new(NEW);
        for command in ["checkupdate", "CheckUpdate", "check-update", "selfupdate check"] {
            let mut term = github.project.run("velix {file}", &["a.txt"]);
            term.wait_for_text("one");
            term.command(command);
            term.wait_for_text("Update available: v99.0.0");
        }
        assert_eq!(github.installed(), current());
        github.publish(OLD, &[]);
        let mut term = github.project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        term.command("checkupdate");
        term.wait_for_text(&format!("Velix is up to date ({})", current()));
        fs::remove_file(github.server(RELEASES)).unwrap();
        term.command("checkupdate");
        term.wait_for_text("Update check failed");
    }

    ["ex:selfupdate", "ex:SelfUpdate"]
    fn selfupdate_installs_a_new_release_while_editing() {
        for command in ["selfupdate", "SelfUpdate"] {
            let github = GitHub::new(NEW);
            let mut term = github.project.run("velix {file}", &["a.txt"]);
            term.wait_for_text("one");
            term.command(command);
            term.wait_for_text("Updated Velix to v99.0.0 (prebuilt binary)");
            assert_eq!(github.installed(), NEW);
            // The editor that is running goes on.
            term.send("x:wq\r");
            assert_eq!(term.exit_code(), 0);
            assert_eq!(fs::read_to_string(github.project.path("a.txt")).unwrap(), "ne\n");
        }
    }

    ["ex:selfupdate", "ex:selfupdate!", "ex:SelfUpdate!"]
    fn only_a_bang_installs_a_release_that_is_not_newer() {
        for command in ["selfupdate!", "SelfUpdate!"] {
            let github = GitHub::new(OLD);
            let mut term = github.project.run("velix {file}", &["a.txt"]);
            term.wait_for_text("one");
            term.command("selfupdate");
            term.wait_for_text("Velix is up to date");
            assert_eq!(github.installed(), current());
            term.command(command);
            term.wait_for_text("Updated Velix to v0.0.1 (prebuilt binary)");
            assert_eq!(github.installed(), OLD);
        }
    }

    ["ex:selfupdate"]
    fn an_update_that_fails_changes_nothing() {
        let github = GitHub::new(NEW);
        fs::write(github.server(CHECKSUMS), format!("{}  {}\n", "0".repeat(64), archive(NEW))).unwrap();
        let mut term = github.project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        term.command("selfupdate");
        term.wait_for_text("Update to v99.0.0 failed: SHA-256 mismatch");
        assert_eq!(github.installed(), current());
    }

    ["shell:velix {file}"]
    fn the_command_that_writes_a_changed_file_in_vim_does_not_install_anything() {
        let github = GitHub::new(NEW);
        let mut term = github.project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("one");
        for command in ["update", "update!", "Update"] {
            term.command(command);
            term.wait_for_text(&format!("Unknown command: :{command}"));
        }
        assert_eq!(github.log().len(), 0);
        assert_eq!(github.installed(), current());
    }

    ["shell:velix {file}"]
    fn the_editor_tells_about_a_new_release_when_it_starts() {
        let github = GitHub::new(NEW).check_at_start();
        for _ in 0..2 {
            let mut term = github.project.run("velix {file}", &["a.txt"]);
            term.wait_for_text("Update available: v99.0.0");
            term.wait_for_text("run :selfupdate");
        }
        assert_eq!(github.installed(), current());
        assert_eq!(github.log().len(), 1, "it does not ask again within hours");
        github.configure("check_interval_hours = 0");
        let mut term = github.project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("Update available: v99.0.0");
        assert_eq!(github.log().len(), 2);
    }

    ["shell:velix {file}"]
    fn the_editor_can_update_itself_when_it_starts() {
        let github = GitHub::new(NEW).check_at_start();
        github.configure("auto_install = true");
        let mut term = github.project.run("velix {file}", &["a.txt"]);
        term.wait_for_text("Updated Velix to v99.0.0 (prebuilt binary)");
        assert_eq!(github.installed(), NEW);
    }

    ["shell:velix {file}", "ex:checkupdate"]
    fn the_check_when_the_editor_starts_can_be_turned_off() {
        let by_config = GitHub::new(NEW).check_at_start();
        by_config.configure("check = false");
        for github in [by_config, GitHub::new(NEW)] {
            let mut term = github.project.run("velix {file}", &["a.txt"]);
            term.wait_for_text("one");
            term.command("checkupdate");
            term.wait_for_text("Update available: v99.0.0");
            assert_eq!(github.log().len(), 1, "only the command asked");
        }
    }
}
