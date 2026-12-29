# Changelog

이 프로젝트의 주요 변경 사항을 기록합니다. 버전은 [Semantic Versioning](https://semver.org/lang/ko/)을 따릅니다.

## [0.1.0-beta.4] - 2026-12-30

### 변경

- 비주얼 모드의 `$`와 `<End>`가 Vim처럼 줄바꿈까지 선택합니다. `v$d`는 다음 줄을 이어 붙이고, `v$h`는 줄의 마지막 글자까지 선택합니다. 이어서 누른 `j`/`k`도 줄마다 줄바꿈까지 잡습니다. 글의 마지막 줄바꿈은 선택하지 않습니다.
- 비주얼 모드의 `l`/`<Right>`와, 더 짧은 줄로 가는 `j`/`k`도 Vim처럼 줄바꿈까지 갑니다. 줄 끝 글자에서 `vld`나, 커서 열보다 짧은 줄로 내려가는 `vjd`는 다음 줄을 이어 붙입니다. 전에는 마지막 글자에서 멈췄습니다.
- 비주얼 모드에서 `o`를 누르면 그 뒤의 `j`/`k`는 옮겨 간 커서의 열을 따릅니다.

### 수정

- 블록 선택에서 `$` 다음의 `h`가 마지막 글자를 건너뛰던 문제
- 비주얼 모드에서 빈 마지막 줄의 `d`가 그 줄을 지우던 문제. 이제 Vim처럼 아무것도 지우지 않습니다.
- Windows 줄바꿈 파일의 빈 줄에서 `vd`가 줄바꿈의 절반만 지우던 문제
- Windows 줄바꿈 파일의 끝에서 비주얼 모드의 `e`가 줄바꿈의 가운데에 멈추던 문제
- 줄바꿈으로 시작하는 글을 붙여넣은 뒤 커서가 줄의 마지막 글자를 벗어나던 문제
- 줄바꿈 없이 끝나는 파일의 끝에서 입력 모드의 `<C-w>`가 한 글자짜리 단어와 그 앞 단어까지 지우던 문제
- 빈 줄에서 `h`를 누르거나 `f`/`F`/`t`/`T`가 글자를 찾지 못하면 `j`/`k`가 원래 열을 잊던 문제
- 빈 줄에서 `*`/`#`가 엉뚱한 곳으로 가던 문제. 이제 움직이지 않습니다.

## [0.1.0-beta.3] - 2026-12-29

### 추가

- 비주얼 모드의 `r{문자}`: 줄바꿈을 뺀 선택한 글자를 모두 `{문자}`로 바꿉니다. 전에는 `r`이 무시되고 뒤에 친 글자가 명령으로 실행되어 `vlrx`가 선택 영역을 지웠습니다.

### 변경

- 비주얼 모드에서도 아직 지원하지 않는 연산자 `=`, `gq`, `gw`, `gc`, `g?`, `zf`, `!`는 글을 바꾸지 않고 선택만 끝냅니다. 전에는 선택이 남아서 `vip=dd`가 문단을 통째로 지웠습니다. `!`는 뒤따르는 셸 명령까지 받습니다.
- 블록 비주얼 모드의 `A`는 블록보다 짧은 줄을 공백으로 채운 뒤 입력합니다. 아무것도 입력하지 않으면 채우지 않습니다. `$A`는 전처럼 채우지 않고 줄 끝에 입력합니다.

### 수정

- 블록 선택이 블록보다 짧은 줄의 마지막 글자까지 잡아서 `d`, `c`, `U`, `p` 등이 블록 밖의 글을 지우거나 바꾸던 문제. 블록에 닿지 않는 줄은 이제 건너뛰며, 블록이 끝난 뒤 커서도 남지 않습니다.
- 블록 선택에서 `$`가 커서 줄의 길이까지만 잡던 문제. 이제 줄마다 끝까지 잡습니다. 전에는 `$A`가 커서 줄보다 긴 줄의 중간에 입력했습니다.

## [0.1.0-beta.2] - 2026-12-29

### 추가

- 연산자 뒤에 검색을 쓸 수 있습니다: `d/패턴`, `c?패턴`, `dn`, `yN` 등. 카운트(`d2/x`), `.` 반복, 매크로, 멀티커서를 지원합니다. 전에는 `d/`만 취소되고 뒤에 친 패턴이 일반 명령으로 실행되어 글이 바뀔 수 있었습니다.

### 변경

- 아직 지원하지 않는 연산자 `=`, `gq`, `gw`, `gc`, `g?`, `zf`, `!`는 뒤따르는 모션이나 텍스트 객체까지 받고 아무 일도 하지 않습니다. 전에는 `=ip`나 `gcip`가 글에 `p`를 입력했습니다. `!ip`는 뒤따르는 셸 명령까지 받습니다.

### 수정

- 여러 커서의 범위가 겹칠 때 `gu`/`gU`/`g~`가 글을 중복시키던 문제 (같은 줄에 커서가 둘일 때 `gU$` 등)

## [0.1.0-beta.1] - 2026-12-28

첫 베타 버전입니다.

### 추가

- 영어 README(`README.en.md`)를 추가했습니다.
- 모든 유저 액션을 검증하는 통합 테스트(`velix-term/tests/actions`)를 추가했습니다. 테스트가 없는 액션이나 목록(`catalog.rs`)에 없는 액션이 있으면 테스트가 실패합니다.

### 변경

- 에디터에서 Velix를 업데이트하는 명령을 `:update`에서 `:selfupdate`로 바꿨습니다 (`:update!` → `:selfupdate!`, `:update check` → `:selfupdate check`). Vim의 `:update`는 바뀐 파일을 저장하는 명령이라 습관대로 입력하면 설치가 시작될 수 있었습니다. `:checkupdate`와 `velix --update`는 그대로입니다.
- 비주얼 모드에서 `A` `C` `D` `I` `O` `R` `X` `r` `.` `<C-r>`은 선택 영역을 무시하고 편집하는 대신 아무 일도 하지 않습니다 (블록의 `I`/`A` 제외).
- 연산자 뒤에 모션이 아닌 키를 누르면 연산자가 취소됩니다.
- 비주얼 모드에서 다른 버퍼나 창으로 이동하면 비주얼 모드가 끝납니다. 스크롤, 진단 이동, 정의 이동, 심볼 이동은 선택 영역을 넓힙니다.
- 피커와 익스플로러에서 `Alt`+문자는 문자로 입력되지 않습니다.
- `cc`, `S`, 여러 줄 `c`는 들여쓰기를 남깁니다.

### 수정

- 릴리즈 워크플로가 지원이 끝난 `macos-14` 러너를 써서 `0.1.0-alpha.14`에 프리빌드 바이너리가 첨부되지 않던 문제 (`macos-26`으로 변경)
- `cw`가 단어의 마지막 글자(한 글자 단어 포함)에서 다음 단어까지 지우던 문제
- `s`가 줄의 마지막 글자에서 엉뚱한 위치에 입력하던 문제
- 빈 줄에서 `ciw`/`diw`가 이웃 줄을 합치고 `C`/`cl`이 동작하지 않던 문제
- 멀티커서의 `j`/`k`가 모든 커서를 같은 열로 옮기던 문제, 검색이나 편집 뒤의 `j`/`k`가 이전 열을 쓰던 문제, `$` 뒤의 `j`/`k`가 줄 끝을 따라가지 않던 문제
- 비주얼 편집을 `u`/`<C-r>`로 되돌리면 노멀 모드에 선택 영역이 남던 문제
- `w`/`b`/`ge`가 빈 줄에 멈추지 않던 문제, `{`/`}`의 이동 위치
- `f`/`t` 계열의 `;` `,` 반복, `dge`, `d{`/`d}`, 여러 줄에 걸친 `di{`, `da"`, `daw`, `dap`의 범위
- `2D` `2C` `2$` `3.`의 카운트, 글자가 모자란 `3rx`
- 줄 단위 삭제·변경·붙여넣기 뒤의 커서 위치와 마지막 줄 처리
- 비주얼 줄·블록 모드의 커서 열, 모드 전환, `o`, `gv`, 검색 확장
- 입력 모드 `<C-w>`가 줄 시작을 넘어 지우던 문제
- 오른쪽 익스플로러에서 `<C-w>w`가 첫 창으로 가지 않던 문제
- 작은 터미널에서 호버 팝업이 패닉을 일으키던 문제
- 분할 창에서 스크롤 높이가 테두리만큼 어긋나던 문제, Which-Key 팝업의 글자 잘림

## [0.1.0-alpha.14] - 2026-12-28

### 추가

- **자동 업데이트 확인 및 설치 (`:update` / `velix --update`)**
  - 시작 시 백그라운드에서 GitHub Releases를 비차단으로 확인(기본 6시간 간격 캐시, 오프라인 시 조용히 무시, `VELIX_NO_UPDATE_CHECK=1`로 비활성화 가능)하고 새 버전이 있으면 상태줄에 알림을 표시합니다.
  - `~/.config/velix/config.toml`의 `[update]` 섹션(`check`, `auto_install`, `include_prerelease`, `check_interval_hours`)과 `:set update_check` / `:set auto_install=true` / `:set update_prerelease`로 동작을 제어할 수 있습니다.
  - 에디터 내부 `:update` / `:update!` / `:checkupdate` 및 CLI `velix --update [--force]` / `velix --check-update` 명령을 지원합니다.
  - 현재 플랫폼의 GitHub Release 프리빌드 바이너리를 `SHA256SUMS.txt` 검증 후 원자적으로 교체하며, 프리빌드 에셋이 없거나 실행 검증에 실패하면 자동으로 `cargo install --locked --git ... --tag <버전> --force velix-term`으로 폴백합니다.
- **GitHub Actions 프리빌드 릴리즈 워크플로 (`.github/workflows/release.yml`)**
  - 릴리즈 게시 시 `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` 바이너리 아카이브와 `SHA256SUMS.txt`를 자동 빌드해 릴리즈에 첨부합니다.

## [0.1.0-alpha.13] - 2026-12-28

### 수정

- **`o` / `O` Insert 모드 커서 가시성 개선**
  - 파일 끝에 개행이 없거나 빈 버퍼에서 `o`로 새 줄을 열 때 마지막 줄이 `~`로 덮이며 커서가 사라지던 렌더링·스크롤·상태줄 계산 버그를 수정했습니다.
  - Insert/Replace 모드에서 터미널 네이티브 커서(`SteadyBar` / `SteadyUnderScore`)를 실제 커서 좌표(전각 문자 폭 포함)에 표시해 커서 위치와 IME 입력 위치가 명확히 보이도록 개선했습니다.
  - 새로 열린 빈 줄과 들여쓰기 줄의 현재 커서 행 전체 폭에 `cursor_line_bg` 하이라이트를 채우고, `catppuccin`/`tokyonight`/`gruvbox`/`helix` 테마에도 구분되는 Insert 커서 색상을 추가했습니다.

## [0.1.0-alpha.12] - 2026-12-25

### 추가

- **다중 버퍼 일괄 저장·종료 Ex 명령 (`:wa` / `:qa` / `:wqa`)**
  - `:wa` / `:wall` (`!`로 디스크 충돌 강제 덮어쓰기): 수정된 모든 버퍼를 한 번에 저장합니다 (LSP `didSave` 알림 및 익스플로러 새로고침 연동).
  - `:wqa` / `:wqall` / `:xa` / `:xall` (`!`로 강제 저장): 수정된 모든 버퍼를 저장하고 분할 창 여부와 관계없이 에디터 전체를 종료합니다. 이름 없는 수정 버퍼나 디스크 충돌이 있으면 종료하지 않고 오류를 표시합니다.
  - `:qa` / `:qall` (`!`로 미저장 변경 폐기): 분할 창 여부와 관계없이 에디터 전체를 종료합니다.

### 변경

- 분할 창이 여러 개 열려 있을 때 `:q`와 `:wq`는 Vim과 동일하게 현재 분할 창만 닫고, 마지막 창일 때 에디터를 종료합니다.

## [0.1.0-alpha.11] - 2026-12-25

### 추가

- **파일 익스플로러 사이드바 위치 설정 (`left` / `right`)**
  - `~/.config/velix/config.toml`의 `[explorer]` 섹션에서 `position = "left"` 또는 `position = "right"`로 사이드바 위치를 지정할 수 있습니다.
  - 에디터 안에서 `:set explorer_position=right` / `:set explorer_position=left` (줄임말 `:set explorer=right`)로 즉시 전환할 수 있으며, 변경 사항이 `config.toml`에 자동 저장됩니다.
  - 위치에 맞춰 창 포커스 방향도 자동으로 연동됩니다 (`left`는 `<C-w>h`/`l`, `right`는 `<C-w>l`/`h`).

## [0.1.0-alpha.10] - 2026-12-25

### 추가

- **내장 사이드바 파일 익스플로러 (`<Space>e` / `<Space>E` / `:Ex`)**
  - `<Space>e`로 좌측 트리 사이드바를 토글하고, `<Space>E` 또는 `:Ex`/`:Explore`/`:E [경로]`로 포커스하며 현재 열린 파일 위치로 자동 펼칩니다.
  - `velix .`, `velix <폴더>`, `:e <폴더>`처럼 디렉터리를 직접 열면 자동으로 해당 폴더에서 파일 익스플로러가 열립니다.
  - Vim 스타일 탐색(`j`/`k`, `gg`/`G`, `<C-d>`/`<C-u>`, `h`/`l`/`Enter`/`Space`), 파일 미리보기(`p`), 수직·수평 분할 열기(`v`/`s`), 창 전환(`<C-w>h`/`l`/`w`, `Esc`)을 지원합니다.
  - 파일·폴더 생성(`a`, `/`로 끝나면 폴더), 이름 변경(`r`, 열린 버퍼 경로 및 LSP 동기화), 삭제 확인(`d` + `y`), 실시간 필터(`/`), 숨김 파일 토글(`H`/`.`), 새로고침(`R`), 경로 복사(`y`/`Y`), 루트 이동(`-`/`C`), 사이드바 너비 조절(`<`/`>`)을 지원합니다.

## [0.1.0-alpha.9] - 2026-12-25

### 추가

- **설정 파일 기반 LSP 서버 선택 및 Java/Zig·Python LSP 확장**
  - `~/.config/velix/config.toml`의 `[lsp.<lang>]` 섹션에서 언어별 `command`, `args`, `enabled`를 직접 지정할 수 있습니다 (`rust`, `python`, `javascript`/`typescript`, `go`, `c`/`cpp`, `java`, `zig`, `json`, `toml`).
  - Python 기본 후보 및 프리셋에 Astral `ty` (`ty server`)와 Meta `pyrefly` (`pyrefly lsp`)를 추가했습니다.
  - **Java** (`.java`, `jdtls`)와 **Zig** (`.zig`/`.zon`, `zls`) 언어 인식, 프로젝트 루트 탐지(`pom.xml`, `build.gradle(.kts)`, `build.zig`, `ty.toml`, `pyrefly.toml` 등), 기본 LSP 서버 실행을 지원합니다.
  - `args` 생략 시 내장 프리셋 인자가 자동 적용되며, 절대 경로 및 `~/...` 실행 파일 경로를 지원합니다.
  - 초기 파일로 실행할 때도 LSP 실행 전에 `config.toml`의 `[lsp.*]` 설정이 먼저 적용되며, `:set`/`:theme` 저장 시에도 `[lsp.*]` 섹션이 유지됩니다.

## [0.1.0-alpha.8] - 2026-12-25

### 추가

- **기본 설정 파일 자동 생성 (`~/.config/velix/config.toml`)**
  - `velix` 첫 실행 시 `~/.config/velix/config.toml` (또는 `$XDG_CONFIG_HOME/velix/config.toml`)이 없으면 주석이 포함된 기본 설정 파일을 자동으로 생성합니다. 기존 설정 파일이나 심볼릭 링크가 이미 있는 경우에는 절대 덮어쓰지 않습니다.
  - 에디터를 열지 않고 바로 기본 설정 파일을 생성할 수 있는 `velix --init-config` CLI 옵션을 추가했습니다.

## [0.1.0-alpha.7] - 2026-12-25

### 수정

- **LSP `go-to-definition`(`gd`) 및 프로토콜 전반 수정**
  - 서버→클라이언트 요청(`workspace/configuration`, `client/registerCapability`, `window/workDoneProgress/create`, `workspace/workspaceFolders`)에 즉시 응답하도록 수정해 언어 서버가 초기화·인덱싱 중 멈추던 문제 해결
  - 열린 파일 기준 상위 디렉터리에서 프로젝트 루트(`Cargo.toml` 최상위 워크스페이스, `go.work`/`go.mod`, `tsconfig.json`/`package.json`, `pyproject.toml`, `compile_commands.json`, `.git`)를 자동 탐지하고 `workspaceFolders`와 `textDocument.definition`(`linkSupport`)·`references`·`synchronization` capabilities 선언 추가
  - `.ts`/`.tsx`/`.jsx`/`.cpp` 파일에 정확한 LSP `languageId`(`typescript`, `typescriptreact`, `javascriptreact`, `cpp`) 전송
  - `Content-Length` 헤더 대소문자 무시 파싱, 요청 FIFO 순서 보장, JSON-RPC 에러 및 서버 종료 시 stderr 내용 상태바/`:lsp` 표시
  - 경로 정규화(심볼릭 링크·`./`/`..`), UTF-16 위치 변환, `:w <새파일>`·`gd` 시 `didOpen` 보장, `:bd` 시 `didClose` 전송, 복수 정의 결과 피커 표시 및 같은 파일 내 정의 이동 시 스크롤 보존
  - 후보 언어 서버에 `basedpyright-langserver`, `vtsls` 추가

## [0.1.0-alpha.6] - 2026-12-25

### 추가

- 설정 파일 영구 저장(`$XDG_CONFIG_HOME/velix/config.toml` 또는 `~/.config/velix/config.toml`): 실행 시 자동 로드되며 `:set`(`clipboard`, `number`, `relativenumber`, `diagnostics`, `tabstop`, `scrolloff`)과 `:theme` 변경 사항을 자동 저장합니다.
- `:set scrolloff=N` (`:set so=N`) 및 `:set clipboard=none` 지원

### 변경

- `clipboard=unnamedplus`(시스템 클립보드 자동 동기화)를 기본값으로 활성화했습니다. 일반 `y`/`yy`/`p`가 바로 시스템 클립보드와 동기화되며, `:set clipboard=`로 해제할 수 있습니다.
- 시스템 클립보드에 반영된 양크 시 상태바에 `(clipboard)`를 표시하고, 클립보드 연결 오류 시 1회 자동 재연결합니다.

### 수정

- `ropey`가 줄로 인식하는 Unicode 줄 구분자(`\u{2028}`, `\u{2029}`, `\u{000B}`, `\u{000C}`, `\u{0085}`, `\r`)가 포함된 텍스트에서 `J`/`gJ` 후 중간 줄바꿈이 남던 문제
- Visual 모드의 `Y`가 선택된 전체 줄을 양크하지 않고 Normal `Y`로 동작하던 문제
- 같은 줄에 여러 커서가 있을 때 `yy`가 같은 줄을 중복 양크하던 문제

## [0.1.0-alpha.5] - 2026-12-25

### 추가

- `gJ`: 들여쓰기를 지우거나 공백을 넣지 않고 줄을 그대로 합칩니다. 비주얼 모드에서는 선택한 줄들을, Normal 모드에서는 `3gJ`처럼 지정한 수만큼 합칩니다.
- `J`와 `gJ`를 키바인딩 도움말(`<Space>?`)과 README에 추가

### 변경

- `J`의 공백 처리가 Vim과 같아졌습니다. 빈 줄, 공백으로 끝나는 줄, `)`로 시작하는 줄을 합칠 때 불필요한 공백을 넣지 않습니다.
- `J` 다음의 커서가 Vim처럼 마지막으로 합친 자리로 이동합니다.
- 합칠 다음 줄이 없으면 `J`가 실패로 처리되어 실행 중인 매크로가 멈춥니다.

### 수정

- 블록 비주얼 모드의 `J`가 선택하지 않은 다음 줄까지 합치던 문제
- 비주얼 `J` 다음의 `u`가 커서를 선택 끝에 두던 문제, `gv`가 합친 줄이 아니라 이전 선택을 복원하던 문제
- `dJ`가 연산자를 취소하지 않고 줄을 합치던 문제

## [0.1.0-alpha.4] - 2026-12-24

### 추가

- 외부 변경 감지: 수정하지 않은 버퍼는 디스크가 바뀌면 자동으로 다시 읽습니다. 커서와 마크는 유지되고 `u`로 되돌릴 수 있습니다.
- 수정한 버퍼의 파일이 디스크에서 바뀌면 경고하고 `:w`와 `:wq`를 거부합니다. `:w!`로 덮어쓰거나 `:e!`로 다시 읽습니다.
- 시스템 클립보드 레지스터 `"+`, `"*`와 `:set clipboard=unnamedplus`
- 터미널 붙여넣기(bracketed paste): 붙여넣은 텍스트에 자동 들여쓰기를 적용하지 않고, Normal 모드에서도 명령으로 실행하지 않습니다.
- 매크로: `q{레지스터}`, `@{레지스터}`, `@@`, 횟수, 이어 쓰기(`qA`). 이동이나 검색, 저장이 실패하면 멈추고, `<C-c>`로 중단하며, `u` 한 번으로 전체를 되돌립니다.

### 수정

- 줄 비주얼 모드의 `c`(`Vc`)가 줄바꿈까지 지워 다음 줄과 합쳐지던 문제
- 마지막 줄의 `dj`와 첫 줄의 `dk`가 현재 줄을 지우던 문제, 짝이 없는 `d%`가 글자를 지우던 문제
- `.`이 반복하던 명령의 이동이 실패하면 나머지 입력을 명령으로 실행하던 문제
- `:w <경로>` 저장이 실패해도 버퍼의 경로가 바뀌던 문제

## [0.1.0-alpha.3] - 2026-12-24

### 추가

- `<C-e>`(아래로 스크롤) / `<C-y>`(위로 스크롤) 뷰포트 줄 단위 스크롤 지원 (`5<C-e>`, `3<C-y>` 등 카운트 접두사 포함)
  - 커서가 `scrolloff`를 포함한 가시 영역 안에 있으면 제자리를 유지하고, 경계를 벗어날 때만 최소한으로 끌어옴
  - `Visual` / `VisualLine` 모드에서 스크롤 시 선택 앵커를 유지한 채 확장

## [0.1.0-alpha.2] - 2026-12-24

### 변경

- `monochrome` 컬러스킴(`minusmo/nvim_new/colors/monochrome.lua`)을 기본 테마로 적용
  - 종이 배경(`#f9f9f9`) + 6단계 그레이 잉크 팔레트 및 Bold/Italic 타이포그래피 기반 구문 강조
  - 모드 반응형 주 커서 색상(Normal `#D9A21B`, Insert `#E8661C`, Visual `#4A86D4`) 및 슬레이트 블루 보조 커서(`#4B6B94`)
  - 고대비 반전 검색 강조(`#111111` 배경 / `#fafafa` 굵은 글자)
- `:theme monochrome`(별칭 `mono`, `default`) 추가 및 인자 없는 `:theme` 기본값 변경
- Linux (`x86_64-unknown-linux-gnu`) 사전 빌드 바이너리 제공

## [0.1.0-alpha.1] - 2026-12-23

첫 알파 버전입니다. 일상적인 편집을 시험해볼 수 있는 단계이며, 중요한 파일은 버전 관리(Git 등) 아래에서 편집하기를 권장합니다.

### 주요 기능

- Vim 모달 편집: 연산자 + 모션/텍스트 오브젝트, 비주얼/줄/블록 모드, 레지스터, 마크, `.` 반복, Ex 명령
- 네이티브 다중 커서: `<C-n>`, `<A-j>`/`<A-k>`, 비주얼 `s`/`S` 정규식 선택
- Tree-sitter 구문 강조 및 AST 텍스트 오브젝트 (Rust, Python, JS, JSON, Go, C, TOML)
- 퍼지 파일/버퍼/심볼/진단 피커, 전역 Grep, 화면 분할, 4종 테마
- 설정 없는 LSP: 진단, hover, 정의/참조 이동, 자동완성

### 릴리즈 전 수정

- `:wq`가 다른 버퍼의 저장되지 않은 변경을 경고 없이 버리던 문제
- `:w <파일>`이 이미 있는 다른 파일을 경고 없이 덮어쓰던 문제 (이제 `:w!` 필요)
- 자동완성을 적용하면 입력하던 단어가 중복되던 문제 (`fmt.Prin` → `fmt.PrinPrintln`)
- LSP 초기화가 끝나기 전에 메시지를 보내던 프로토콜 위반, 그리고 종료된 언어 서버가 계속 시작 중으로 표시되던 문제
- `.`이 연산자 + 모션(`dw`, `cw`, `dt)`)과 카운트를 반복하지 않고 이전 명령을 실행하던 문제
- `R` 모드에서 커서가 전진하지 않던 문제
- 역방향 비주얼 선택이 시작 문자를 빠뜨리고, `V` + `k`가 잘못된 줄을 선택하던 문제
- 비주얼 `J`와 `3J`가 잘못된 줄을 합치던 문제
- `:s` 치환 문자열에서 `$`가 사라지고 `\/`의 백슬래시가 남던 문제. 이제 Vim의 `&`, `\1` 문법을 지원합니다.

### 알려진 제한

- `:s`와 검색의 패턴은 Vim 정규식이 아니라 Rust `regex` 문법입니다 (`\(a\)` 대신 `(a)`).
- 미지원: `gUU`/`guu`/`g~~`, `d*`/`d#`, 연산자 `=`(들여쓰기), `gq`/`gw`(줄 바꿈), `gc`(주석), `g?`, `zf`(접기), `!`(셸 필터). 입력해도 글을 바꾸지 않습니다.
- `r<CR>`과 `r<Tab>`은 아직 지원하지 않습니다.
- `p`와 `i`/`a` 등 입력 명령, 텍스트 객체, 검색 이동은 카운트(`3p`, `3ix`, `d2aw`, `2n`)를 무시합니다. 연산자 뒤의 검색(`d2n`)은 카운트를 따릅니다.
- 비주얼 모드에서 한 편집은 `.`으로 반복되지 않습니다.
- 블록 선택의 `>`/`<`는 블록의 열부터가 아니라 줄 전체를 옮깁니다. `{`/`}`는 공백만 있는 줄에도 멈춥니다. 복사한 줄을 줄 맨 앞부터 선택한 글자 위에 `p`로 붙여넣으면 Vim과 달리 위에 빈 줄이 남지 않습니다. `g_`는 없습니다.
- 스왑/복구 파일이 없습니다.
- 매크로는 피커, 파일 익스플로러, 도움말 안에서 누른 키를 녹화하지 않으며, 재생 중 이들이 열리면 멈춥니다.
- SSH로 접속한 서버에서는 `"+`와 기본 `y`가 사용자 컴퓨터의 클립보드에 닿지 않습니다 (OSC 52 미지원). Velix 안에서의 복사와 붙여넣기는 됩니다.
- UTF-8이 아닌 파일은 열 수 없습니다.
- LSP 이름 변경과 코드 액션은 아직 지원하지 않습니다.
- TypeScript 파일은 JavaScript 문법으로, C++ 파일은 C 문법으로 강조합니다. Java와 Zig는 구문 강조가 없습니다.
- 사전 빌드 바이너리는 macOS와 Linux(각각 `x86_64`, `aarch64`)만 제공합니다. Linux와 Windows에서는 테스트하지 않았습니다.

[0.1.0-beta.4]: https://github.com/minusmo/velix/compare/v0.1.0-beta.3...v0.1.0-beta.4
[0.1.0-beta.3]: https://github.com/minusmo/velix/compare/v0.1.0-beta.2...v0.1.0-beta.3
[0.1.0-beta.2]: https://github.com/minusmo/velix/compare/v0.1.0-beta.1...v0.1.0-beta.2
[0.1.0-beta.1]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.14...v0.1.0-beta.1
[0.1.0-alpha.14]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.13...v0.1.0-alpha.14
[0.1.0-alpha.13]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.12...v0.1.0-alpha.13
[0.1.0-alpha.12]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.11...v0.1.0-alpha.12
[0.1.0-alpha.11]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.10...v0.1.0-alpha.11
[0.1.0-alpha.10]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.9...v0.1.0-alpha.10
[0.1.0-alpha.9]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.8...v0.1.0-alpha.9
[0.1.0-alpha.8]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.7...v0.1.0-alpha.8
[0.1.0-alpha.7]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.6...v0.1.0-alpha.7
[0.1.0-alpha.6]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.5...v0.1.0-alpha.6
[0.1.0-alpha.5]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.4...v0.1.0-alpha.5
[0.1.0-alpha.4]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.3...v0.1.0-alpha.4
[0.1.0-alpha.3]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.2...v0.1.0-alpha.3
[0.1.0-alpha.2]: https://github.com/minusmo/velix/compare/v0.1.0-alpha.1...v0.1.0-alpha.2
[0.1.0-alpha.1]: https://github.com/minusmo/velix/releases/tag/v0.1.0-alpha.1
