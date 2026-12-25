# todo-cli-rs

A lean Rust rewrite of `todo.cli` and `zigtodo`. Both binaries share one plain-text task file at `%USERPROFILE%\Desktop\todo.txt` on Windows or `$HOME/Desktop/todo.txt` on Linux, overridable via `TODO_CLI_FILE`.

## Binaries

- `todo-cli` — cross-platform command-line interface with `--json` output for scripts and agents.
- `todopanel` — native Win32 edge-reveal and AppBar docked panel with live Windows dark/light theme sync and Deepgram voice dictation.

## Improvements over the Zig original

- Atomic temp-file-and-rename persistence prevents task file truncation on crash or power loss.
- Live file-change auto-reload keeps the Windows panel synchronized with `todo-cli` edits.
- Strict bounds-clamped selection fixes out-of-bounds index drift after deleting or clearing tasks.
- Fixed Win32 `waveIn` callback message handling (`WIM_DATA`) and full JSON decoding for Deepgram transcripts.
- Unbounded task count with UTF-8 boundary-safe text sanitization and redacted API key handling.

## CLI usage

```sh
todo-cli list [--all] [--json]
todo-cli add "buy oat milk"
todo-cli done <n>
todo-cli undone <n>
todo-cli edit <n> "new text"
todo-cli rm <n>
todo-cli clear --yes
todo-cli clear --done --yes
todo-cli path
todo-cli --doctor
```

## Windows panel shortcuts

- Hover middle quarter of right screen edge or press `Ctrl+Alt+Space` to toggle panel.
- `Ctrl+Alt+Shift+Space` toggles Windows AppBar docked mode (width draggable on left edge, saved in `%APPDATA%\zigtodo\config.txt`).
- `Ctrl+Alt+D` starts/stops Deepgram voice dictation (reads `DEEPGRAM_API_KEY` env var or `deepgram.key` beside the executable).
- `j`/`k` or `Up`/`Down` move selection, `Ctrl+Enter` edits inline, `Space`/`Enter`/`Ctrl+E` toggles done, `Delete` removes, `Ctrl+Delete` opens clear prompt, `Esc` hides panel.

## Downloads

Pre-built Windows (`todo-cli-windows-x64.exe`, `todopanel-windows-x64.exe`) and Linux (`todo-cli-linux-x64`) binaries with `SHA256SUMS.txt` are published on the [GitHub Releases](https://github.com/valentinyeo/todo-cli-rs/releases) page.

## Verification

- Functional verification skill: `.claude/skills/verify-todo-cli/SKILL.md`
- Formal invariant verification skill: `.claude/skills/formal-verify-todo-cli/SKILL.md`
