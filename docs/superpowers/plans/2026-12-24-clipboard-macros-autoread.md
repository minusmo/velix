# 외부 변경 감지 · 시스템 클립보드 · 매크로 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 외부에서 바뀐 파일을 안전하게 다루고, 시스템 클립보드와 Vim 매크로를 지원한다.

**Architecture:** `velix-core`의 `Document`가 디스크 상태를 추적하고 줄 단위 diff로 다시 읽는다. `velix-vim`은 키 기록, 클립보드 트레이트, 실패 신호를 제공하고 외부 I/O는 하지 않는다. `velix-term`이 주기적 확인, 실제 클립보드, 매크로 재생 큐를 맡는다.

**Tech Stack:** Rust 2021, `similar` 3 (줄 diff), `arboard` 3 (`default-features = false`, `wayland-data-control`), crossterm bracketed paste.

**Spec:** `docs/superpowers/specs/2026-12-24-clipboard-macros-autoread-design.md`

## Global Constraints

- 별도 언급이 없는 동작은 Vim을 따른다.
- 테스트는 실제 시스템 클립보드를 읽거나 쓰지 않는다. `App::new`는 클립보드를 연결하지 않고 `main.rs`가 연결한다.
- 사용자 메시지는 기존처럼 영어, 문서는 한국어로 쓴다.
- 커밋은 사용자가 요청할 때만 한다.

## Review Focus

- 저장 도중 비어 있거나 일부만 쓰인 파일: 같은 상태가 두 번 연속 보일 때만 다시 읽는다. (Task 1)
- 다시 읽은 파일이 UTF-8이 아님: 버퍼를 유지하고 한 번만 알린다. (Task 1)
- 클립보드에 이미지처럼 텍스트가 아닌 것이 있음: 예전 텍스트를 붙여넣지 않는다. (Task 2)
- 자기 자신을 부르는 매크로가 끝나지 않음: `Ctrl-C`로 멈출 수 있다. (Task 4)
- 매크로 재생 중 저장이 거부됨: 뒤따르는 키를 실행하지 않는다. (Task 4)

---

### Task 1: 외부 변경 감지와 다시 읽기

**Files:** Modify `velix-core/src/document.rs`, `velix-core/src/lib.rs`, `velix-core/Cargo.toml`, `Cargo.toml`, `velix-vim/src/ex.rs`, `velix-vim/src/engine.rs`, `velix-term/src/app.rs`, `velix-term/src/main.rs`, `velix-term/src/ui.rs`

**Interfaces (Produces):**
- `enum DiskStatus { Unchanged, Changed, Deleted }`
- `Document::check_disk(&mut self) -> DiskStatus`: 수정 시각과 크기가 지난번과 다를 때만 내용을 읽어 해시를 비교한다.
- `Document::disk_status(&self) -> DiskStatus`, `Document::disk_settled(&self) -> bool`: 마지막 두 번의 확인에서 파일이 같았는지.
- `Document::reload(&mut self) -> Result<bool>`: 텍스트가 바뀌었으면 `true`. 커서와 마크는 줄 단위 diff로 옮긴다.
- `VimEngine::is_idle(&self) -> bool`, `ExCommand::Reload { force }`, `EditorEffect::Reload { force }`
- `App::poll_disk(&mut self) -> bool`: 화면에 보이는 것이 바뀌었으면 `true`.

- [ ] core 테스트: 위쪽에 줄이 추가되고 아래 줄도 바뀐 파일을 다시 읽으면 커서가 같은 글자에 남는다. `undo` 한 번으로 이전 텍스트가 돌아온다. 같은 내용으로 다시 쓰면 `Unchanged`. 삭제하면 `Deleted`. 없던 경로에 파일이 생기면 `Changed`.
- [ ] app 테스트: 수정 안 한 버퍼는 두 번째 `poll_disk`에서 다시 읽는다. 수정한 버퍼는 유지되고 `:w`, `:wq`가 거부되며 `:w!`와 `:e!`가 동작한다. `:e`는 수정한 버퍼를 거부한다. Insert 모드에서는 미룬다. UTF-8이 아니면 버퍼를 유지하고 메시지를 반복하지 않는다. 삭제된 파일은 `:w`로 다시 생긴다.
- [ ] 실패 확인 → 구현 → `cargo test --workspace` 통과
- [ ] `main.rs`: 500ms 간격으로 `poll_disk`를 부르고, 바뀐 것이 없으면 다시 그리지 않는다. 상태줄에 `[disk changed]` / `[deleted]`를 표시한다.

### Task 2: 시스템 클립보드 레지스터

**Files:** Create `velix-term/src/clipboard.rs`. Modify `velix-vim/src/registers.rs`, `velix-vim/src/engine.rs`, `velix-term/src/app.rs`, `velix-term/src/main.rs`, `velix-term/Cargo.toml`

**Interfaces (Produces):**
- `trait Clipboard { fn get(&mut self) -> Result<Option<String>, String>; fn set(&mut self, text: &str) -> Result<(), String>; }`: `Ok(None)`은 텍스트가 없다는 뜻.
- `Registers::set_clipboard(Box<dyn Clipboard>)`, `Registers::unnamed_clipboard: bool`, `Registers::take_error() -> Option<String>`
- `Registers::read(&mut self, reg: Option<char>) -> Option<RegisterContent>` (소유권 반환으로 변경)

- [ ] 엔진 테스트(가짜 클립보드): `"+yy` 뒤 `"*p`가 줄 단위로 붙는다. 외부 텍스트 `x\r\n`은 줄 단위 `x\n`. 여러 커서로 복사한 뒤 같은 커서에 붙이면 각자 값이 붙는다. 이미지면 아무것도 붙이지 않는다. 오류면 내부 값으로 동작하고 상태 메시지를 낸다. 기본 `yy`는 클립보드를 건드리지 않고, `:set clipboard=unnamedplus` 뒤에는 쓴다.
- [ ] 실패 확인 → 구현 → 통과

### Task 3: 터미널 붙여넣기

**Files:** Modify `velix-vim/src/engine.rs`, `velix-term/src/app.rs`, `velix-term/src/main.rs`

**Interfaces (Produces):** `VimEngine::handle_paste(&mut self, doc, text: &str) -> Vec<EditorEffect>`, `App::handle_paste(&mut self, text: &str)`

- [ ] 엔진 테스트: Insert에서 들여쓴 여러 줄이 그대로 들어간다. Normal에서 `dd` 텍스트를 붙여도 줄이 지워지지 않고 `u` 한 번으로 취소된다. `\r`은 줄바꿈이 된다. Visual에서는 선택을 바꾸고 기본 레지스터를 유지한다. 명령줄에는 첫 줄만 들어가고 실행되지 않는다. `VcX`는 줄바꿈을 유지한다(버그 수정).
- [ ] 실패 확인 → 구현 → 통과. `main.rs`에서 bracketed paste를 켜고 종료와 패닉 때 끈다.

### Task 4: 매크로

**Files:** Modify `velix-vim/src/key.rs`, `velix-vim/src/registers.rs`, `velix-vim/src/engine.rs`, `velix-core/src/history.rs`, `velix-core/src/document.rs`, `velix-term/src/app.rs`, `velix-term/src/main.rs`, `velix-term/src/ui.rs`

**Interfaces (Produces):**
- `key::keys_to_string(&[KeyEvent]) -> String`, `key::parse_key_sequence(&str) -> Vec<KeyEvent>` (`engine.rs`에서 이동, `<lt>`, `<NL>`, 방향키, `<C-Space>` 추가). 레지스터 텍스트의 실제 줄바꿈은 Enter로 읽고, 붙여넣은 줄바꿈은 `<NL>`로 쓴다.
- `VimEngine::replay_key(doc, key)`: 녹화하지 않는 키 처리. `take_failed() -> bool`, `recording_register() -> Option<char>`, `record_replacement(deleted: usize, inserted: &str)`
- `EditorEffect::PlayMacro { keys: Vec<KeyEvent>, count: usize }`
- `Document::begin_undo_block()` / `end_undo_block()`: 안쪽 그룹이 끝나도 유지되는 바깥 그룹
- `App::macro_running()`, `App::step_macro()`: 한 번에 최대 30ms 재생

- [ ] key 테스트: 모든 특수 키, `<`, `>`, 조합 키의 왕복 변환
- [ ] 엔진 테스트: 녹화 내용이 레지스터에 들어가고 `"ap`로 꺼내진다. `qA`는 이어 쓴다. `.`는 펼치지 않고 녹화한다. 실패 신호: 마지막 줄의 `j`, 없는 `fx`, 없는 검색, 없는 텍스트 오브젝트, 마지막 줄의 `dj`(줄도 지우지 않음). 실패 아님: 줄 끝의 `$`, 빈 줄의 `x`.
- [ ] app 테스트: `3@a`, `@@`, `100@a`가 파일 끝에서 멈춤, 재귀 매크로, `:bn`이 든 매크로가 다음 버퍼를 수정, `u` 한 번으로 전체 취소, `:w` 거부 시 중단, `Ctrl-C` 중단, 자동완성 결과 녹화
- [ ] 실패 확인 → 구현 → 통과. 상태줄에 `recording @a` 표시

### Task 5: 문서와 전체 확인

- [ ] `README.md` 키 표, `CHANGELOG.md`의 `[Unreleased]`와 알려진 제한, 도움말 창 갱신
- [ ] `cargo test --workspace`, `cargo clippy --workspace --all-targets`(새 경고 없음)
- [ ] 실제 터미널에서 실행해 외부 변경, `"+y`, 붙여넣기, 매크로를 확인
