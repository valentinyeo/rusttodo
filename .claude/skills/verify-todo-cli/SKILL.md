---
name: verify-todo-cli
description: Drive the compiled todo-cli and todopanel binaries end-to-end with an isolated todo store, verifying CLI CRUD, JSON output, atomic persistence, and panel headless self-test.
---

# Verify todo-cli-rs

## Launch

Build the binaries once on GitHub Actions (`ubuntu-latest` or `windows-latest`):

```sh
cargo build --release
```

Do not build locally on shared VPS hosts. Point `TODO_CLI_FILE` to an isolated temporary file so verification never touches the user's `Desktop/todo.txt`.

## Doctor

Run the read-only health check on both binaries:

```sh
TODO_CLI_FILE=/tmp/verify-todo.txt target/release/todo-cli --doctor
target/release/todopanel --doctor
```

Expected: exit code `0` and stdout starting with `ok version=`.

## Drive

Run the bundled end-to-end harness against the release binaries:

```sh
python3 .claude/skills/verify-todo-cli/scripts/verify.py --bin-dir target/release
```

The harness executes the real `todo-cli` binary through `path`, `add`, `list`, `list --json`, `done`, `undone`, `edit`, `rm`, `clear` (refused without `--yes`), `clear --done --yes`, and `clear --yes`, inspects the on-disk `todo.txt` file directly after each mutation, and drives `todopanel --version`, `todopanel --doctor`, and `todopanel --self-test`.

## Evidence

Proof artifacts are written to `artifacts/verify-evidence/verify-report.json` with:
- Exact command argv, exit code, stdout, and stderr for every step.
- On-disk `todo.txt` contents captured after mutations.
- Binary size in bytes and platform metadata.

## Cleanup

The harness creates a temporary directory for `TODO_CLI_FILE` and deletes only that scratch directory in a `finally` block. `artifacts/verify-evidence/verify-report.json` is preserved after cleanup.

## Helpers

- `.claude/skills/verify-todo-cli/scripts/verify.py` — executable Python 3 harness (`--bin-dir <dir>`).
- `.claude/skills/verify-todo-cli/features/README.md` — feature map index.
