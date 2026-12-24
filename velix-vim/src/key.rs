#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Enter,
    Esc,
    Backspace,
    Delete,
    Tab,
    BackTab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    pub code: KeyCode,
    pub ctrl: bool,
    pub alt: bool,
}

impl KeyEvent {
    pub const fn char(c: char) -> Self {
        Self {
            code: KeyCode::Char(c),
            ctrl: false,
            alt: false,
        }
    }

    pub const fn ctrl(c: char) -> Self {
        Self {
            code: KeyCode::Char(c),
            ctrl: true,
            alt: false,
        }
    }

    pub const fn alt(c: char) -> Self {
        Self {
            code: KeyCode::Char(c),
            ctrl: false,
            alt: true,
        }
    }

    pub const fn special(code: KeyCode) -> Self {
        Self {
            code,
            ctrl: false,
            alt: false,
        }
    }
}

const KEY_NAMES: &[(&str, KeyCode)] = &[
    ("CR", KeyCode::Enter),
    ("Enter", KeyCode::Enter),
    ("Esc", KeyCode::Esc),
    ("BS", KeyCode::Backspace),
    ("Backspace", KeyCode::Backspace),
    ("Del", KeyCode::Delete),
    ("Tab", KeyCode::Tab),
    ("S-Tab", KeyCode::BackTab),
    ("Left", KeyCode::Left),
    ("Right", KeyCode::Right),
    ("Up", KeyCode::Up),
    ("Down", KeyCode::Down),
    ("Home", KeyCode::Home),
    ("End", KeyCode::End),
    ("PageUp", KeyCode::PageUp),
    ("PageDown", KeyCode::PageDown),
    ("Space", KeyCode::Char(' ')),
    ("lt", KeyCode::Char('<')),
    ("gt", KeyCode::Char('>')),
    // A line break that was pasted, as opposed to a press of Enter.
    ("NL", KeyCode::Char('\n')),
];

/// Write keys in Vim notation (`ciwfoo<Esc>`), the form macros have inside registers.
pub fn keys_to_string(keys: &[KeyEvent]) -> String {
    let mut out = String::new();
    for key in keys {
        match key.code {
            KeyCode::Char(c) if !key.ctrl && !key.alt && !matches!(c, '<' | '\n') => out.push(c),
            code => {
                out.push('<');
                if key.ctrl {
                    out.push_str("C-");
                }
                if key.alt {
                    out.push_str("A-");
                }
                match (KEY_NAMES.iter().find(|(_, k)| *k == code), code) {
                    (Some((name, _)), _) => out.push_str(name),
                    (None, KeyCode::Char(c)) => out.push(c),
                    (None, _) => unreachable!("every special key has a name"),
                }
                out.push('>');
            }
        }
    }
    out
}

/// Read keys in Vim notation. A real line break counts as Enter, so a yanked line can be
/// run as a macro; anything in `<...>` that is not a key name is taken literally.
pub fn parse_key_sequence(seq: &str) -> Vec<KeyEvent> {
    let mut out = Vec::new();
    let mut rest = seq;
    while let Some(c) = rest.chars().next() {
        if let Some((key, len)) = parse_named_key(rest) {
            out.push(key);
            rest = &rest[len..];
            continue;
        }
        out.push(match c {
            '\n' => KeyEvent::special(KeyCode::Enter),
            c => KeyEvent::char(c),
        });
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Parse a leading `<Name>`, returning the key and the length of its notation.
fn parse_named_key(s: &str) -> Option<(KeyEvent, usize)> {
    let inner = s.strip_prefix('<')?;
    let end = inner.find('>')?;
    let mut name = &inner[..end];
    let (mut ctrl, mut alt) = (false, false);
    loop {
        if let Some(r) = name.strip_prefix("C-").filter(|r| !r.is_empty()) {
            ctrl = true;
            name = r;
        } else if let Some(r) = name.strip_prefix("A-").filter(|r| !r.is_empty()) {
            alt = true;
            name = r;
        } else {
            break;
        }
    }
    let mut chars = name.chars();
    let code = match (chars.next(), chars.next()) {
        (Some(c), None) if ctrl || alt => KeyCode::Char(c),
        _ => KEY_NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?.1,
    };
    Some((KeyEvent { code, ctrl, alt }, end + 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_survives_the_round_trip_through_text() {
        let codes = KEY_NAMES
            .iter()
            .map(|(_, code)| *code)
            .chain("aZ0-\"\t\\한C".chars().map(KeyCode::Char));
        for code in codes {
            for (ctrl, alt) in [(false, false), (true, false), (false, true), (true, true)] {
                let keys = [KeyEvent::char('<'), KeyEvent { code, ctrl, alt }, KeyEvent::char('>')];
                let text = keys_to_string(&keys);
                assert_eq!(parse_key_sequence(&text), keys, "{text}");
                assert!(!text.contains('\n'), "{text:?}");
            }
        }
    }

    #[test]
    fn text_that_only_looks_like_notation_is_literal() {
        let literal = |s: &str| s.chars().map(KeyEvent::char).collect::<Vec<_>>();
        assert_eq!(parse_key_sequence("<<"), literal("<<"));
        assert_eq!(parse_key_sequence("<a>"), literal("<a>"));
        assert_eq!(parse_key_sequence("i<div>"), literal("i<div>"));
    }

    #[test]
    fn a_line_break_in_a_register_is_enter() {
        assert_eq!(parse_key_sequence(":w\n"), parse_key_sequence(":w<CR>"));
        assert_ne!(parse_key_sequence("<NL>"), parse_key_sequence("<CR>"));
    }
}
