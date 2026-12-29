# Velix — Vim, 그러나 Helix 엔진을 가진 터미널 에디터

**한국어** | [English](README.en.md)

**Velix**는 **Vim의 모달 편집 문법(`Verb → Motion` / 텍스트 오브젝트 / Ex 명령)**을 **Helix 스타일의 현대적 코어 엔진(`Rope` 버퍼, 네이티브 다중 커서 `Selection`, 트랜잭션 기반 `ChangeSet`, 트리형 Undo, Tree-sitter, 내장 퍼지 피커 & 비동기 LSP)** 위에 결합한 Rust 터미널 에디터입니다.

## 아키텍처 (4개 워크스페이스 크레이트)

- **`velix-core`**: Helix 스타일 편집 코어 엔진
  - `ropey::Rope` 기반 대용량 버퍼
  - `Selection` (`SmallVec<[Range; 1]>`) — 항상 정렬되고 겹치지 않도록 자동 정규화되는 네이티브 다중 커서
  - `ChangeSet` / `Transaction` — 다중 커서 동시 편집을 단일 원자적 트랜잭션으로 적용하고, `invert()` 및 `map_pos()`로 커서/마크/진단 위치를 자동 추적
  - `History` — Revision-tree 기반 Undo/Redo 히스토리 + Insert/Change 세션 단위 그룹 Undo
  - `Syntax` — `tree-sitter` 증분 파싱, 뷰포트 범위 한정 고속 구문 강조(Rust, Python, JS/TS, JSON, Go, C, TOML), AST 텍스트 오브젝트(`if`/`af`, `ic`/`ac`, `ia`/`aa`, `im`/`am`), AST 선택 확장/축소(`<A-o>`/`<A-i>`), 문서 심볼 추출
- **`velix-vim`**: Vim 모달 상태 머신 & 파서
  - `[count][register][operator][count][motion | text-object]` 조합 문법 (`3dw`, `ci"`, `daf`, `"ayiw`, `2dd`, `>>`, `guap`, `gUiw`, `dt)`)
  - 모든 Vim 연산자가 현재 활성화된 **모든 다중 커서**에 동시에 단일 `Transaction`으로 실행
  - `Normal`, `Insert`, `Visual`, `VisualLine`, `VisualBlock`(블록 선택을 다중 커서로 매핑해 `I`/`A` 동시 입력 지원), `Replace`, `Command`, `Search`, `MultiCursorRegex` 모드
  - `.`(Dot Repeat), 다중 커서 대응 레지스터(`""`, `"0`, `"a`-`"z`, `"_`), 시스템 클립보드(`"+`, `"*`), 매크로(`q`/`@`), 마크(`m`/`'`/`` ` ``), Ex 명령(`:w`, `:q`, `:wq`, `:e`, `:%s/pat/rep/g`, `:set`, `:theme`, `:lsp`), Which-Key 힌트
- **`velix-lsp`**: 설정 없는 내장 비동기 LSP 클라이언트 (+ `config.toml` 오버라이드)
  - `tokio` 기반 stdio JSON-RPC 2.0 (`Content-Length` 프레이밍)
  - 언어별 서버 자동 탐지 (`rust-analyzer`, `ty`/`pyrefly`/`basedpyright-langserver`/`pyright-langserver`/`pylsp`, `typescript-language-server`/`vtsls`, `gopls`, `clangd`, `jdtls`, `zls`, `vscode-json-language-server`, `taplo`) 및 `~/.config/velix/config.toml`의 `[lsp.<lang>]`로 서버·인자·활성화 여부 직접 지정 가능
  - `publishDiagnostics`, `hover`, `definition`, `references`, `completion` 지원
- **`velix-term`**: `ratatui` + `crossterm` 기반 TUI 바이너리 (`velix`)
  - `nucleo-matcher`(Helix의 퍼지 매처) + `ignore` 기반 파일 피커 / 버퍼 피커 / 실시간 전역 Grep / AST 심볼 피커 / 진단 피커 + 실시간 미리보기
  - 수직/수평 화면 분할(`<C-w>v`, `<C-w>s`, `<C-w>h/j/k/l`, `<C-w>q`), Which-Key 팝업, 인라인 진단 가상 텍스트, 5종 True-Color 테마(기본: `monochrome`, 외 `catppuccin`, `tokyonight`, `gruvbox`, `helix`)

> **베타 버전 (0.1.0-beta.4)** — 아직 안정 버전이 아닙니다. 버전 관리 중인 파일에서 사용하기를 권장하며, 미지원 기능은 [CHANGELOG의 알려진 제한](CHANGELOG.md#알려진-제한)을 확인하세요.

## 설치

**소스에서 설치** (macOS / Linux — Rust와 C 컴파일러 필요)

```bash
cargo install --locked --git https://github.com/minusmo/velix --tag v0.1.0-beta.4 velix-term
```

`velix`를 처음 실행하면 `~/.config/velix/config.toml` (또는 `$XDG_CONFIG_HOME/velix/config.toml`)이 없을 때 기본 설정 파일이 자동으로 생성됩니다. 에디터를 열지 않고 미리 생성하려면 `velix --init-config`를 실행하면 됩니다.

### 자동 업데이트 확인 및 설치

`velix`는 시작 시 백그라운드에서 GitHub Releases를 비차단으로 확인합니다(기본 6시간 간격 캐시, 오프라인 시 조용히 무시, `VELIX_NO_UPDATE_CHECK=1`로 임시 비활성화 가능). 새 버전이 있으면 상태줄에 알림을 표시합니다.

- **수동 확인 / 설치**:
  - 에디터 내부: `:checkupdate` (또는 `:selfupdate check`), `:selfupdate` (강제 재설치 `:selfupdate!`)
  - CLI: `velix --check-update`, `velix --update` (강제 재설치 `velix --update --force`)
- **설치 방식**: 현재 플랫폼(`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`)에 맞는 GitHub Release 프리빌드 바이너리를 `SHA256SUMS.txt` 검증 후 원자적으로 교체하며, 프리빌드 바이너리가 없거나 실행 검증에 실패하면 자동으로 `cargo install --locked --git ... --tag <버전> --force velix-term`으로 폴백합니다.
- **설정 (`~/.config/velix/config.toml` 또는 `:set`)**:

```toml
[update]
check = true              # 시작 시 백그라운드 확인 (:set update_check / noupdate_check)
auto_install = false      # true로 설정하면 새 버전 발견 시 백그라운드 자동 설치 (:set auto_install=true)
include_prerelease = true # 알파/베타 프리릴리즈 포함 여부 (:set update_prerelease / noupdate_prerelease)
check_interval_hours = 6  # 자동 확인 최소 간격(시간, 0이면 매 실행 확인)
```

### LSP 서버 선택 (`~/.config/velix/config.toml`)

기본적으로 언어별 후보 중 `PATH`에 설치된 서버를 자동 실행하지만, `[lsp.<언어>]` 섹션에서 원하는 서버를 직접 지정할 수 있습니다. `args`를 생략하면 내장 프리셋(`ty` → `["server"]`, `pyrefly` → `["lsp"]`, `jdtls`/`zls` → `[]` 등)이 자동 적용됩니다.

```toml
[lsp.python]
command = "ty"          # 또는 "pyrefly", "basedpyright", "pyright", "pylsp"

[lsp.java]
command = "jdtls"
# args = ["-data", "/path/to/workspace"]

[lsp.zig]
command = "zls"
```

## 빌드 및 실행

```bash
# 테스트 실행
cargo test --workspace

# 유저 액션 통합 테스트만 실행 (액션 목록: velix-term/tests/actions/catalog.rs)
cargo test -p velix-term --test actions

# 릴리즈 빌드 및 실행
cargo run --release -- [파일경로...]
```

## 핵심 키바인딩

### Vim 모달 문법 (다중 커서 자동 지원)
| 키 | 동작 |
|---|---|
| `d` / `c` / `y` / `>` / `<` + 이동 | 삭제 / 변경 / 복사 / 들여쓰기 (`3dw`, `ci"`, `dt)`, `dd`, `yy`, `D`, `C`) |
| `v` / `V` / `<C-v>` | 문자 / 줄 / 블록 비주얼 모드 (블록에서 `I` / `A` 동시 입력) |
| `J` / `gJ` | 선택한 줄들을 한 줄로 합치기: 들여쓰기를 지우고 공백으로 연결 / 그대로 연결 (Normal 모드에서는 `3J`처럼 줄 수 지정) |
| `u` / `<C-r>` / `.` | 그룹 Undo / Redo / Dot Repeat |
| `/` / `?` / `n` / `N` / `*` / `#` | 정규식 검색 및 단어 검색 |
| `y` / `p` (`"+y` / `"+p`) | 시스템 클립보드와 기본 동기화 (`clipboard=unnamedplus`, `:set clipboard=`로 해제, `~/.config/velix/config.toml`에 자동 저장) |
| `qa` … `q` / `@a` / `@@` / `3@a` | 매크로 녹화 / 재생 / 마지막 매크로 재생 / 횟수 지정 (`qA`는 이어 쓰기, `<C-c>`로 중단) |
| `:w`, `:wa`, `:q`, `:qa`, `:wq`, `:wqa`/`wqall`/`xa`, `:selfupdate`, `:checkupdate`, `:%s/a/b/g`, `:theme`, `:set` | Ex 명령 (`:set`과 `:theme` 변경은 `~/.config/velix/config.toml`에 저장, 강제 실행은 `!`) |
| `:w!` / `:e!` | 디스크에서 바뀐 파일 덮어쓰기 / 다시 읽기 (수정하지 않은 버퍼는 자동으로 다시 읽음) |

### Helix 엔진 다중 커서 & Tree-sitter 기능
| 키 | 동작 |
|---|---|
| `<C-n>` | 현재 단어/선택과 동일한 다음 항목에 커서 추가 |
| `<A-j>` / `<A-k>` | 아래 / 위 줄에 커서 추가 |
| Visual `s` / `S` | 선택 영역 내 정규식 매치 전체를 다중 커서로 선택 / 분할 |
| `(` / `)` / `<A-,>` | 주 커서 순환 / 단일 커서로 축소 |
| `<A-o>` / `<A-i>` | Tree-sitter AST 노드 단위 선택 확장 / 축소 |
| `if`/`af`, `ic`/`ac`, `ia`/`aa`, `im`/`am` | Tree-sitter 함수 / 클래스·구조체 / 인자 / 주석 텍스트 오브젝트 |
| `]f` / `[f`, `]c` / `[c` | 다음 / 이전 함수 또는 클래스로 이동 |

### 내장 올인원 Leader (`<Space>`) & 파일 익스플로러 / LSP
| 키 | 동작 |
|---|---|
| `<Space>e` / `<Space>E` / `:Ex [경로]` | 파일 익스플로러 사이드바 토글 / 포커스 및 현재 파일 위치 펼치기 (`velix .`으로 디렉터리 직접 열기, `config.toml`의 `[explorer] position = "left"\|"right"` 또는 `:set explorer_position=right`로 위치 변경 가능) |
| 익스플로러 내 `j`/`k`/`h`/`l`/`Enter` | 트리 탐색, 폴더 접기·펼치기, 파일 열기 (`p`: 미리보기, `v`/`s`: 분할 열기, `<C-w>h`/`l`: 창 전환) |
| 익스플로러 내 `a` / `r` / `d` / `/` / `H` | 파일·폴더 생성(`/`로 끝나면 폴더) / 이름 변경 / 삭제 확인 / 실시간 필터 / 숨김 파일 토글 (`-`/`C` 루트 이동, `<`/`>` 너비 조절) |
| `<Space>f` / `b` / `/` | 퍼지 파일 피커 / 버퍼 스위처 / 전역 Grep |
| `<Space>s` / `d` | 문서 심볼 피커(Tree-sitter) / LSP 진단 피커 |
| `K` (`<Space>k`) / `gd` / `gr` | LSP Hover / 정의로 이동 / 참조 찾기 |
| `]d` / `[d` | 다음 / 이전 진단으로 이동 |
| Insert `<C-Space>` | LSP 자동완성 팝업 |
| `<C-w>v` / `s` / `h,j,k,l` / `q` | 화면 분할 및 창 이동/닫기 |
| `<Space>?` | 키바인딩 도움말 팝업 |
