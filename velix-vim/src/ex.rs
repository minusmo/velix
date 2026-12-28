#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExCommand {
    Write { path: Option<String>, force: bool },
    WriteAll { force: bool },
    Quit { force: bool },
    QuitAll { force: bool },
    WriteQuit { path: Option<String>, force: bool },
    WriteQuitAll { force: bool },
    Edit { path: String },
    Reload { force: bool },
    BufferNext,
    BufferPrev,
    BufferDelete { force: bool },
    BufferList,
    GotoLine(usize),
    Substitute {
        all_lines: bool,
        pattern: String,
        replacement: String,
        global: bool,
    },
    SetOption { name: String, value: Option<String> },
    Theme(String),
    Explore { path: Option<String> },
    Update { check_only: bool, force: bool },
    LspInfo,
    Help,
    Unknown(String),
}

pub fn parse_ex_command(input: &str) -> ExCommand {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return ExCommand::Unknown(String::new());
    }

    // Pure line number `:42`
    if let Ok(line_num) = trimmed.parse::<usize>() {
        return ExCommand::GotoLine(line_num);
    }

    // Substitute: `:%s/pat/rep/g` or `:s/pat/rep/g`
    if let Some(rest) = trimmed.strip_prefix("%s/") {
        return parse_substitute(true, rest);
    }
    if let Some(rest) = trimmed.strip_prefix("s/") {
        return parse_substitute(false, rest);
    }

    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap_or("");
    let arg = parts.next().map(|s| s.trim()).filter(|s| !s.is_empty());

    match cmd {
        "w" | "write" | "w!" | "write!" => ExCommand::Write {
            path: arg.map(ToString::to_string),
            force: cmd.ends_with('!'),
        },
        "wa" | "wall" | "wa!" | "wall!" => ExCommand::WriteAll {
            force: cmd.ends_with('!'),
        },
        "q" | "quit" => ExCommand::Quit { force: false },
        "q!" | "quit!" => ExCommand::Quit { force: true },
        "qa" | "qall" | "qa!" | "qall!" => ExCommand::QuitAll {
            force: cmd.ends_with('!'),
        },
        "wq" | "x" | "xit" | "wq!" | "x!" | "xit!" => ExCommand::WriteQuit {
            path: arg.map(ToString::to_string),
            force: cmd.ends_with('!'),
        },
        "wqa" | "wqall" | "xa" | "xall" | "wqa!" | "wqall!" | "xa!" | "xall!" => {
            ExCommand::WriteQuitAll {
                force: cmd.ends_with('!'),
            }
        }
        "e" | "edit" | "e!" | "edit!" => match arg {
            Some(p) => ExCommand::Edit {
                path: p.to_string(),
            },
            None => ExCommand::Reload {
                force: cmd.ends_with('!'),
            },
        },
        "bn" | "bnext" => ExCommand::BufferNext,
        "bp" | "bprev" | "bprevious" => ExCommand::BufferPrev,
        "bd" | "bdelete" => ExCommand::BufferDelete { force: false },
        "bd!" | "bdelete!" => ExCommand::BufferDelete { force: true },
        "ls" | "buffers" => ExCommand::BufferList,
        "set" => {
            if let Some(spec) = arg {
                if let Some((k, v)) = spec.split_once('=') {
                    ExCommand::SetOption {
                        name: k.trim().to_string(),
                        value: Some(v.trim().to_string()),
                    }
                } else {
                    ExCommand::SetOption {
                        name: spec.to_string(),
                        value: None,
                    }
                }
            } else {
                ExCommand::Unknown("Usage: :set <option>[=<value>]".to_string())
            }
        }
        "theme" | "colorscheme" => ExCommand::Theme(arg.unwrap_or("monochrome").to_string()),
        "Ex" | "Explore" | "E" | "explorer" => ExCommand::Explore {
            path: arg.map(ToString::to_string),
        },
        // Not `update`: in Vim that writes the file if it was changed.
        "selfupdate" | "SelfUpdate" | "selfupdate!" | "SelfUpdate!" => {
            let force = cmd.ends_with('!');
            let check_only = matches!(arg, Some("check" | "--check" | "status"));
            ExCommand::Update { check_only, force }
        }
        "checkupdate" | "CheckUpdate" | "check-update" => ExCommand::Update {
            check_only: true,
            force: false,
        },
        "lsp" | "lsp-info" | "LspInfo" => ExCommand::LspInfo,
        "h" | "help" => ExCommand::Help,
        _ => ExCommand::Unknown(format!("Unknown command: :{trimmed}")),
    }
}

fn parse_substitute(all_lines: bool, rest: &str) -> ExCommand {
    let mut segments = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            cur.push(ch);
            continue;
        }
        if ch == '/' {
            segments.push(cur);
            cur = String::new();
        } else {
            cur.push(ch);
        }
    }
    segments.push(cur);

    let pattern = segments.first().cloned().unwrap_or_default();
    let replacement = segments.get(1).cloned().unwrap_or_default();
    let flags = segments.get(2).map(|s| s.as_str()).unwrap_or("");
    let global = flags.contains('g');

    ExCommand::Substitute {
        all_lines,
        pattern,
        replacement,
        global,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ex_commands() {
        assert_eq!(parse_ex_command("42"), ExCommand::GotoLine(42));
        assert_eq!(
            parse_ex_command("%s/foo/bar/g"),
            ExCommand::Substitute {
                all_lines: true,
                pattern: "foo".into(),
                replacement: "bar".into(),
                global: true,
            }
        );
        assert_eq!(
            parse_ex_command("w src/main.rs"),
            ExCommand::Write {
                path: Some("src/main.rs".into()),
                force: false,
            }
        );
        assert_eq!(parse_ex_command("theme tokyonight"), ExCommand::Theme("tokyonight".into()));
        assert_eq!(parse_ex_command("Ex"), ExCommand::Explore { path: None });
        assert_eq!(
            parse_ex_command("Explore src"),
            ExCommand::Explore {
                path: Some("src".into())
            }
        );
        assert_eq!(parse_ex_command("wa"), ExCommand::WriteAll { force: false });
        assert_eq!(parse_ex_command("wall!"), ExCommand::WriteAll { force: true });
        assert_eq!(parse_ex_command("qa"), ExCommand::QuitAll { force: false });
        assert_eq!(parse_ex_command("qall!"), ExCommand::QuitAll { force: true });
        assert_eq!(parse_ex_command("wqa"), ExCommand::WriteQuitAll { force: false });
        assert_eq!(parse_ex_command("wqall"), ExCommand::WriteQuitAll { force: false });
        assert_eq!(parse_ex_command("wqall!"), ExCommand::WriteQuitAll { force: true });
        assert_eq!(parse_ex_command("xa"), ExCommand::WriteQuitAll { force: false });
        assert_eq!(parse_ex_command("xall!"), ExCommand::WriteQuitAll { force: true });
        assert_eq!(
            parse_ex_command("selfupdate"),
            ExCommand::Update {
                check_only: false,
                force: false,
            }
        );
        assert_eq!(
            parse_ex_command("selfupdate!"),
            ExCommand::Update {
                check_only: false,
                force: true,
            }
        );
        assert_eq!(
            parse_ex_command("selfupdate check"),
            ExCommand::Update {
                check_only: true,
                force: false,
            }
        );
        assert_eq!(
            parse_ex_command("checkupdate"),
            ExCommand::Update {
                check_only: true,
                force: false,
            }
        );
    }
}
