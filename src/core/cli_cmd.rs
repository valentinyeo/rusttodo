use std::path::Path;

use serde::Serialize;

use crate::core::store::{TaskIndex, TodoStore};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    List { show_all: bool, as_json: bool },
    Add { text: String },
    Done { index: TaskIndex },
    Undone { index: TaskIndex },
    Edit { index: TaskIndex, text: String },
    Remove { index: TaskIndex },
    Clear { yes: bool, done_only: bool },
    Path,
    Sync,
    Doctor,
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    pub exit_code: u8,
    pub stdout: String,
    pub stderr: String,
    pub mutated: bool,
}

impl CommandResult {
    fn ok(stdout: impl Into<String>, mutated: bool) -> Self {
        Self {
            exit_code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
            mutated,
        }
    }

    fn err(stderr: impl Into<String>) -> Self {
        Self {
            exit_code: 1,
            stdout: String::new(),
            stderr: stderr.into(),
            mutated: false,
        }
    }
}

#[derive(Serialize)]
struct JsonTask<'a> {
    i: usize,
    done: bool,
    text: &'a str,
}

pub fn usage_text() -> &'static str {
    concat!(
        "usage: rusttodo <command> [args]\n\n",
        "  list [--all] [--json]   list tasks (active only unless --all)\n",
        "  add <text...>           add a task\n",
        "  done|undone <n>         set completion of task n\n",
        "  edit <n> <text...>      replace task n's text\n",
        "  rm <n>                  delete task n\n",
        "  clear --yes [--done]    delete every task (or only checked tasks)\n",
        "  path                    print the store path\n",
        "  sync                    sync with the cloud (when configured)\n",
        "  --doctor                check store path and readability\n",
        "  --version               print version\n",
        "  --help                  show this help\n",
    )
}

pub fn parse_args(args: &[String]) -> Result<Command, CommandResult> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err(CommandResult {
            exit_code: 1,
            stdout: usage_text().to_string(),
            stderr: String::new(),
            mutated: false,
        });
    };

    match cmd {
        "--help" | "-h" | "help" => Ok(Command::Help),
        "--version" | "-V" | "version" => Ok(Command::Version),
        "--doctor" | "doctor" => Ok(Command::Doctor),
        "list" | "ls" => {
            let mut show_all = false;
            let mut as_json = false;
            for flag in &args[1..] {
                match flag.as_str() {
                    "--all" | "-a" => show_all = true,
                    "--json" => as_json = true,
                    other => {
                        return Err(CommandResult::err(format!(
                            "rusttodo: unknown flag for list: {other}\n"
                        )));
                    }
                }
            }
            Ok(Command::List { show_all, as_json })
        }
        "path" => Ok(Command::Path),
        "add" | "a" => {
            let text = args[1..].join(" ");
            if text.trim().is_empty() {
                return Err(CommandResult::err("rusttodo: nothing to add\n"));
            }
            Ok(Command::Add { text })
        }
        "done" | "undone" => {
            let Some(raw) = args.get(1) else {
                return Err(CommandResult::err("rusttodo: missing task number\n"));
            };
            let Some(index) = TaskIndex::parse(raw) else {
                return Err(CommandResult::err("rusttodo: bad task number\n"));
            };
            if cmd == "done" {
                Ok(Command::Done { index })
            } else {
                Ok(Command::Undone { index })
            }
        }
        "edit" => {
            if args.len() < 3 {
                return Err(CommandResult::err("rusttodo: usage: edit <n> <text...>\n"));
            }
            let Some(index) = TaskIndex::parse(&args[1]) else {
                return Err(CommandResult::err("rusttodo: bad task number\n"));
            };
            let text = args[2..].join(" ");
            if text.trim().is_empty() {
                return Err(CommandResult::err("rusttodo: empty replacement text\n"));
            }
            Ok(Command::Edit { index, text })
        }
        "rm" | "remove" => {
            let Some(raw) = args.get(1) else {
                return Err(CommandResult::err("rusttodo: missing task number\n"));
            };
            let Some(index) = TaskIndex::parse(raw) else {
                return Err(CommandResult::err("rusttodo: bad task number\n"));
            };
            Ok(Command::Remove { index })
        }
        "clear" => {
            let mut yes = false;
            let mut done_only = false;
            for flag in &args[1..] {
                match flag.as_str() {
                    "--yes" | "-y" => yes = true,
                    "--done" | "--checked" | "-d" => done_only = true,
                    other => {
                        return Err(CommandResult::err(format!(
                            "rusttodo: unknown flag for clear: {other}\n"
                        )));
                    }
                }
            }
            Ok(Command::Clear { yes, done_only })
        }
        "sync" => Ok(Command::Sync),
        _ => Err(CommandResult {
            exit_code: 1,
            stdout: usage_text().to_string(),
            stderr: format!("rusttodo: unknown command: {cmd}\n"),
            mutated: false,
        }),
    }
}

pub fn execute(cmd: Command, store: &mut TodoStore, store_path: &Path) -> CommandResult {
    match cmd {
        Command::Help => CommandResult::ok(usage_text(), false),
        Command::Version => CommandResult::ok(format!("rusttodo {VERSION}\n"), false),
        Command::Path => CommandResult::ok(format!("{}\n", store_path.display()), false),
        Command::Doctor => {
            let exists = store_path.exists();
            let active = store.active_count();
            let total = store.len();
            CommandResult::ok(
                format!(
                    "ok version={VERSION} store={} exists={exists} total={total} active={active}\n",
                    store_path.display()
                ),
                false,
            )
        }
        Command::List { show_all, as_json } => {
            if as_json {
                let items: Vec<JsonTask<'_>> = store
                    .tasks()
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| show_all || !t.done)
                    .map(|(i, t)| JsonTask {
                        i: i + 1,
                        done: t.done,
                        text: &t.text,
                    })
                    .collect();
                let mut json = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
                json.push('\n');
                CommandResult::ok(json, false)
            } else {
                let mut out = String::new();
                for (i, t) in store.tasks().iter().enumerate() {
                    if !show_all && t.done {
                        continue;
                    }
                    let mark = if t.done { 'x' } else { ' ' };
                    out.push_str(&format!("{:>3}. [{}] {}\n", i + 1, mark, t.text));
                }
                if out.is_empty() {
                    out.push_str("(no tasks)\n");
                }
                CommandResult::ok(out, false)
            }
        }
        Command::Add { text } => match store.add(&text) {
            Some(idx) => CommandResult::ok(format!("added #{}\n", idx.one_based()), true),
            None => CommandResult::err("rusttodo: nothing to add\n"),
        },
        Command::Done { index } => {
            if store.set_done(index, true) {
                CommandResult::ok("", true)
            } else {
                CommandResult::err("rusttodo: no such task\n")
            }
        }
        Command::Undone { index } => {
            if store.set_done(index, false) {
                CommandResult::ok("", true)
            } else {
                CommandResult::err("rusttodo: no such task\n")
            }
        }
        Command::Edit { index, text } => match store.edit(index, &text) {
            Some(true) => CommandResult::ok("", true),
            Some(false) => CommandResult::err("rusttodo: no such task\n"),
            None => CommandResult::err("rusttodo: empty replacement text\n"),
        },
        Command::Remove { index } => {
            if store.remove(index) {
                CommandResult::ok("", true)
            } else {
                CommandResult::err("rusttodo: no such task\n")
            }
        }
        Command::Clear { yes, done_only } => {
            if !yes {
                return CommandResult::err("rusttodo: refusing to clear without --yes\n");
            }
            if done_only {
                store.clear_done();
            } else {
                store.clear_all();
            }
            CommandResult::ok("", true)
        }
        Command::Sync => CommandResult::err("rusttodo: cloud sync is not configured yet\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn strs(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn cli_crud_and_json_parity() {
        let path = PathBuf::from("/tmp/todo.txt");
        let mut store = TodoStore::new();

        let res = execute(
            parse_args(&strs(&["add", "buy", "oat", "milk"])).unwrap(),
            &mut store,
            &path,
        );
        assert_eq!(res.exit_code, 0);
        assert_eq!(res.stdout, "added #1\n");
        assert!(res.mutated);

        let res = execute(
            parse_args(&strs(&["add", "quote \"and\" \\slash"])).unwrap(),
            &mut store,
            &path,
        );
        assert_eq!(res.stdout, "added #2\n");

        let res = execute(
            parse_args(&strs(&["done", "1"])).unwrap(),
            &mut store,
            &path,
        );
        assert_eq!(res.exit_code, 0);

        let res = execute(
            parse_args(&strs(&["list", "--json"])).unwrap(),
            &mut store,
            &path,
        );
        let parsed: serde_json::Value = serde_json::from_str(&res.stdout).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 1);
        assert_eq!(parsed[0]["i"], 2);
        assert_eq!(parsed[0]["done"], false);
        assert_eq!(parsed[0]["text"], "quote \"and\" \\slash");

        let res = execute(
            parse_args(&strs(&["list", "--all", "--json"])).unwrap(),
            &mut store,
            &path,
        );
        let parsed: serde_json::Value = serde_json::from_str(&res.stdout).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 2);

        let res = execute(parse_args(&strs(&["clear"])).unwrap(), &mut store, &path);
        assert_eq!(res.exit_code, 1);
        assert!(!res.mutated);

        let res = execute(
            parse_args(&strs(&["clear", "--done", "--yes"])).unwrap(),
            &mut store,
            &path,
        );
        assert_eq!(res.exit_code, 0);
        assert_eq!(store.len(), 1);
        assert_eq!(store.tasks()[0].text, "quote \"and\" \\slash");
    }
}
