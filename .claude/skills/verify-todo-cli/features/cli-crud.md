# CLI CRUD & JSON Output

## Sub-features
- Add tasks (`add`, `a`) with multi-word and Unicode text
- List active tasks (`list`, `ls`) and all tasks (`--all`, `-a`)
- Machine-readable `--json` output (`[{"i","done","text"}, ...]`)
- Mark tasks `done` and `undone` by 1-based index
- Replace task text with `edit <n> <text...>`
- Delete single task with `rm <n>` or `remove <n>`
- Clear checked tasks (`clear --done --yes`) or all tasks (`clear --yes`), refusing without `--yes`

## How to get to it (user POV)
Run `todo-cli <subcommand>` from any terminal or agent shell.

## Driving it with verify.py
Run `python3 .claude/skills/verify-todo-cli/scripts/verify.py --bin-dir target/release`. Assert exit code `0` on valid commands, exit code `1` on `clear` without `--yes` and invalid indices, exact JSON structure on `list --json`, and exact plain-text lines on `todo.txt`.

## Gotchas
- Task indices are 1-based and match `list --all` order, not display order (active-before-done).
- `clear` without `--yes` must exit non-zero and leave the file untouched.
