# Velix — Vim, but powered by a Helix-style engine

[한국어](README.md) | **English**

**Velix** is a terminal editor written in Rust. It combines **Vim's modal editing grammar (`Verb → Motion`, text objects, Ex commands)** with a **modern, Helix-style core engine (`Rope` buffers, native multi-cursor `Selection`, transactional `ChangeSet`s, tree-shaped undo, Tree-sitter, a built-in fuzzy picker, and async LSP)**.

## Architecture (4 workspace crates)

- **`velix-core`**: the Helix-style editing engine
  - Large-file buffers backed by `ropey::Rope`
  - `Selection` (`SmallVec<[Range; 1]>`) — native multi-cursor, automatically normalized so ranges are always sorted and never overlap
  - `ChangeSet` / `Transaction` — applies simultaneous edits from every cursor as a single atomic transaction, and tracks cursor, mark, and diagnostic positions through `invert()` and `map_pos()`
  - `History` — undo/redo backed by a revision tree, with undo grouped by Insert/Change session
  - `Syntax` — incremental `tree-sitter` parsing, fast viewport-only syntax highlighting (Rust, Python, JS/TS, JSON, Go, C, TOML), AST text objects (`if`/`af`, `ic`/`ac`, `ia`/`aa`, `im`/`am`), AST selection expand/shrink (`<A-o>`/`<A-i>`), and document symbol extraction
- **`velix-vim`**: the Vim modal state machine and parser
  - Composable `[count][register][operator][count][motion | text-object]` grammar (`3dw`, `ci"`, `daf`, `"ayiw`, `2dd`, `>>`, `guap`, `gUiw`, `dt)`)
  - Every Vim operator runs on **all active cursors** at once, as a single `Transaction`
  - `Normal`, `Insert`, `Visual`, `VisualLine`, `VisualBlock` (block selections map to multiple cursors, so `I`/`A` type on every line at once), `Replace`, `Command`, `Search`, and `MultiCursorRegex` modes
  - `.` (dot repeat), multi-cursor-aware registers (`""`, `"0`, `"a`-`"z`, `"_`), system clipboard (`"+`, `"*`), macros (`q`/`@`), marks (`m`/`'`/`` ` ``), Ex commands (`:w`, `:q`, `:wq`, `:e`, `:%s/pat/rep/g`, `:set`, `:theme`, `:lsp`), and Which-Key hints
- **`velix-lsp`**: a built-in, zero-config async LSP client (with `config.toml` overrides)
  - stdio JSON-RPC 2.0 on `tokio` (`Content-Length` framing)
  - Automatic server detection per language (`rust-analyzer`, `ty`/`pyrefly`/`basedpyright-langserver`/`pyright-langserver`/`pylsp`, `typescript-language-server`/`vtsls`, `gopls`, `clangd`, `jdtls`, `zls`, `vscode-json-language-server`, `taplo`), or set the server, its arguments, and whether it is enabled yourself with `[lsp.<lang>]` in `~/.config/velix/config.toml`
  - Supports `publishDiagnostics`, `hover`, `definition`, `references`, and `completion`
- **`velix-term`**: the TUI binary (`velix`), built on `ratatui` + `crossterm`
  - File picker, buffer picker, live global grep, AST symbol picker, and diagnostics picker, all with live preview, built on `nucleo-matcher` (Helix's fuzzy matcher) and `ignore`
  - Vertical/horizontal splits (`<C-w>v`, `<C-w>s`, `<C-w>h/j/k/l`, `<C-w>q`), Which-Key popup, inline diagnostic virtual text, and 5 true-color themes (`monochrome` by default, plus `catppuccin`, `tokyonight`, `gruvbox`, and `helix`)

> **Beta (0.1.0-beta.4)** — not a stable release yet. We recommend using it on files under version control. For unsupported features, see [Known limitations in the CHANGELOG](CHANGELOG.md#알려진-제한) (in Korean).

## Installation

**From source** (macOS / Linux — requires Rust and a C compiler)

```bash
cargo install --locked --git https://github.com/minusmo/velix --tag v0.1.0-beta.4 velix-term
```

The first time you run `velix`, it creates a default config file at `~/.config/velix/config.toml` (or `$XDG_CONFIG_HOME/velix/config.toml`) if there isn't one. To create it without opening the editor, run `velix --init-config`.

### Checking for and installing updates

At startup, `velix` checks GitHub Releases in the background without blocking. The result is cached for 6 hours by default, being offline is silently ignored, and `VELIX_NO_UPDATE_CHECK=1` turns the check off temporarily. When a new version is available, a notice appears in the status line.

- **Check / install manually**:
  - In the editor: `:checkupdate` (or `:selfupdate check`), `:selfupdate` (force a reinstall with `:selfupdate!`)
  - From the CLI: `velix --check-update`, `velix --update` (force a reinstall with `velix --update --force`)
- **How it installs**: Velix downloads the prebuilt GitHub Release binary for your platform (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`), verifies it against `SHA256SUMS.txt`, and swaps it in atomically. If there is no prebuilt binary, or the new binary fails its run check, it automatically falls back to `cargo install --locked --git ... --tag <version> --force velix-term`.
- **Configuration (`~/.config/velix/config.toml` or `:set`)**:

```toml
[update]
check = true              # Check in the background at startup (:set update_check / noupdate_check)
auto_install = false      # Set to true to install new versions in the background (:set auto_install=true)
include_prerelease = true # Include alpha/beta pre-releases (:set update_prerelease / noupdate_prerelease)
check_interval_hours = 6  # Minimum hours between automatic checks (0 checks on every launch)
```

### Choosing LSP servers (`~/.config/velix/config.toml`)

By default, Velix starts whichever candidate server for the language is installed on your `PATH`. To pick one yourself, use an `[lsp.<language>]` section. If you omit `args`, the built-in preset is used (`ty` → `["server"]`, `pyrefly` → `["lsp"]`, `jdtls`/`zls` → `[]`, and so on).

```toml
[lsp.python]
command = "ty"          # or "pyrefly", "basedpyright", "pyright", "pylsp"

[lsp.java]
command = "jdtls"
# args = ["-data", "/path/to/workspace"]

[lsp.zig]
command = "zls"
```

## Building and running

```bash
# Run the tests
cargo test --workspace

# Run only the user-action integration tests (action list: velix-term/tests/actions/catalog.rs)
cargo test -p velix-term --test actions

# Build and run in release mode
cargo run --release -- [file...]
```

## Key bindings

### Vim modal grammar (multi-cursor aware)
| Key | Action |
|---|---|
| `d` / `c` / `y` / `>` / `<` + motion | Delete / change / yank / indent (`3dw`, `ci"`, `dt)`, `dd`, `yy`, `D`, `C`) |
| `v` / `V` / `<C-v>` | Character / line / block Visual mode (`I` / `A` in a block type on every line at once) |
| `J` / `gJ` | Join the selected lines: strip indentation and join with spaces / join as is (in Normal mode, give a line count, as in `3J`) |
| `u` / `<C-r>` / `.` | Grouped undo / redo / dot repeat |
| `/` / `?` / `n` / `N` / `*` / `#` | Regex search and word search |
| `y` / `p` (`"+y` / `"+p`) | Synced with the system clipboard by default (`clipboard=unnamedplus`; turn off with `:set clipboard=`; saved automatically to `~/.config/velix/config.toml`) |
| `qa` … `q` / `@a` / `@@` / `3@a` | Record a macro / play it / replay the last one / play it N times (`qA` appends, `<C-c>` interrupts) |
| `:w`, `:wa`, `:q`, `:qa`, `:wq`, `:wqa`/`wqall`/`xa`, `:selfupdate`, `:checkupdate`, `:%s/a/b/g`, `:theme`, `:set` | Ex commands (`:set` and `:theme` changes are saved to `~/.config/velix/config.toml`; add `!` to force) |
| `:w!` / `:e!` | Overwrite / reload a file that changed on disk (unmodified buffers reload automatically) |

### Helix-engine multi-cursor and Tree-sitter features
| Key | Action |
|---|---|
| `<C-n>` | Add a cursor at the next match of the current word/selection |
| `<A-j>` / `<A-k>` | Add a cursor on the line below / above |
| Visual `s` / `S` | Select every regex match in the selection as multiple cursors / split the selection on matches |
| `(` / `)` / `<A-,>` | Cycle the primary cursor / collapse to a single cursor |
| `<A-o>` / `<A-i>` | Expand / shrink the selection by Tree-sitter AST node |
| `if`/`af`, `ic`/`ac`, `ia`/`aa`, `im`/`am` | Tree-sitter function / class or struct / argument / comment text objects |
| `]f` / `[f`, `]c` / `[c` | Jump to the next / previous function or class |

### Built-in all-in-one Leader (`<Space>`), file explorer, and LSP
| Key | Action |
|---|---|
| `<Space>e` / `<Space>E` / `:Ex [path]` | Toggle the file explorer sidebar / focus it and reveal the current file (open a directory directly with `velix .`; change its side with `[explorer] position = "left"\|"right"` in `config.toml` or `:set explorer_position=right`) |
| `j`/`k`/`h`/`l`/`Enter` in the explorer | Move through the tree, collapse/expand folders, open files (`p`: preview, `v`/`s`: open in a split, `<C-w>h`/`l`: switch windows) |
| `a` / `r` / `d` / `/` / `H` in the explorer | Create a file or folder (end the name with `/` for a folder) / rename / delete with confirmation / live filter / toggle hidden files (`-`/`C` change the root, `<`/`>` resize) |
| `<Space>f` / `b` / `/` | Fuzzy file picker / buffer switcher / global grep |
| `<Space>s` / `d` | Document symbol picker (Tree-sitter) / LSP diagnostics picker |
| `K` (`<Space>k`) / `gd` / `gr` | LSP hover / go to definition / find references |
| `]d` / `[d` | Jump to the next / previous diagnostic |
| Insert `<C-Space>` | LSP completion popup |
| `<C-w>v` / `s` / `h,j,k,l` / `q` | Split windows, move between them, and close them |
| `<Space>?` | Key binding help popup |
