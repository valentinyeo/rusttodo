# Persistence & Environment Override

## Sub-features
- Default store resolves to `Desktop/todo.txt` (via `SHGetKnownFolderPath` on Windows for OneDrive support)
- `TODO_CLI_FILE` environment variable overrides the store path for both CLI and GUI
- Atomic temp-file-and-rename write prevents partial/corrupted files
- Exact `[ ] ` and `[x] ` line format interoperable with manual text editing

## How to get to it (user POV)
Set `TODO_CLI_FILE` or inspect `todo-cli path` and open `todo.txt` in any text editor.

## Driving it with verify.py
Set `TODO_CLI_FILE` to a temp path inside an empty directory, run `todo-cli path` and mutations, confirm parent directories are created automatically, zero `.tmp.*` files remain after save, and file contents match `[ ] ` / `[x] ` lines exactly.

## Gotchas
- Empty or whitespace-only `TODO_CLI_FILE` falls back to the default Desktop path.
