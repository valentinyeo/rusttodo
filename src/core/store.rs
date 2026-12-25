use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const MAX_TEXT_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskIndex(usize);

impl TaskIndex {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n = trimmed.parse::<usize>().ok()?;
        if n == 0 {
            return None;
        }
        Some(Self(n))
    }

    pub fn from_one_based(n: usize) -> Option<Self> {
        if n == 0 {
            None
        } else {
            Some(Self(n))
        }
    }

    pub fn one_based(self) -> usize {
        self.0
    }

    pub fn zero_based(self) -> usize {
        self.0 - 1
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub done: bool,
    pub text: String,
}

impl Task {
    pub fn new(raw_text: &str, done: bool) -> Option<Self> {
        let cleaned = sanitize_task_text(raw_text)?;
        Some(Self {
            done,
            text: cleaned,
        })
    }
}

pub fn sanitize_task_text(raw: &str) -> Option<String> {
    let single_line: String = raw
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let trimmed = single_line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut end = trimmed.len().min(MAX_TEXT_BYTES);
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let result = trimmed[..end].trim();
    if result.is_empty() {
        None
    } else {
        Some(result.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TodoStore {
    tasks: Vec<Task>,
}

impl TodoStore {
    pub fn new() -> Self {
        Self { tasks: Vec::new() }
    }

    pub fn from_tasks(tasks: Vec<Task>) -> Self {
        Self { tasks }
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.tasks.iter().filter(|t| !t.done).count()
    }

    pub fn parse(content: &str) -> Self {
        let mut tasks = Vec::new();
        for raw_line in content.split('\n') {
            let line = raw_line.trim_matches(|c| c == ' ' || c == '\t' || c == '\r');
            if line.is_empty() {
                continue;
            }
            let (done, body) = if let Some(rest) = line.strip_prefix("[x] ") {
                (true, rest)
            } else if let Some(rest) = line.strip_prefix("[X] ") {
                (true, rest)
            } else if let Some(rest) = line.strip_prefix("[ ] ") {
                (false, rest)
            } else if line.len() >= 4
                && line.as_bytes()[0] == b'['
                && line.as_bytes()[2] == b']'
                && line.as_bytes()[3] == b' '
            {
                let b = line.as_bytes()[1];
                (b == b'x' || b == b'X', &line[4..])
            } else {
                (false, line)
            };
            if let Some(task) = Task::new(body, done) {
                tasks.push(task);
            }
        }
        Self { tasks }
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for task in &self.tasks {
            if task.done {
                out.push_str("[x] ");
            } else {
                out.push_str("[ ] ");
            }
            out.push_str(&task.text);
            out.push('\n');
        }
        out
    }

    pub fn load_from_path(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(content) => Ok(Self::parse(&content)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::new()),
            Err(err) => Err(err),
        }
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let payload = self.serialize();
        let tmp_path = temp_sibling_path(path);
        {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(payload.as_bytes())?;
            file.sync_all()?;
        }
        if let Err(err) = fs::rename(&tmp_path, path) {
            #[cfg(windows)]
            {
                if path.exists() {
                    let _ = fs::remove_file(path);
                    if fs::rename(&tmp_path, path).is_ok() {
                        return Ok(());
                    }
                }
            }
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    pub fn add(&mut self, raw_text: &str) -> Option<TaskIndex> {
        let task = Task::new(raw_text, false)?;
        self.tasks.push(task);
        TaskIndex::from_one_based(self.tasks.len())
    }

    pub fn set_done(&mut self, idx: TaskIndex, done: bool) -> bool {
        let i = idx.zero_based();
        if let Some(task) = self.tasks.get_mut(i) {
            task.done = done;
            true
        } else {
            false
        }
    }

    pub fn toggle_done(&mut self, zero_idx: usize) -> bool {
        if let Some(task) = self.tasks.get_mut(zero_idx) {
            task.done = !task.done;
            true
        } else {
            false
        }
    }

    pub fn edit(&mut self, idx: TaskIndex, raw_text: &str) -> Option<bool> {
        let i = idx.zero_based();
        if i >= self.tasks.len() {
            return Some(false);
        }
        let cleaned = sanitize_task_text(raw_text)?;
        self.tasks[i].text = cleaned;
        Some(true)
    }

    pub fn remove(&mut self, idx: TaskIndex) -> bool {
        let i = idx.zero_based();
        if i < self.tasks.len() {
            self.tasks.remove(i);
            true
        } else {
            false
        }
    }

    pub fn clear_all(&mut self) {
        self.tasks.clear();
    }

    pub fn clear_done(&mut self) {
        #[cfg(feature = "break-invariant")]
        {
            self.tasks.clear();
            return;
        }
        #[cfg(not(feature = "break-invariant"))]
        self.tasks.retain(|t| !t.done);
    }

    pub fn display_order(&self) -> Vec<usize> {
        let mut order = Vec::with_capacity(self.tasks.len());
        for (i, t) in self.tasks.iter().enumerate() {
            if !t.done {
                order.push(i);
            }
        }
        for (i, t) in self.tasks.iter().enumerate() {
            if t.done {
                order.push(i);
            }
        }
        order
    }
}

fn temp_sibling_path(target: &Path) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("todo.txt");
    let tmp_name = format!(".{file_name}.tmp.{pid}.{nanos}");
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_roundtrip() {
        let raw = "[ ] buy oat milk\n[x] ship tray icon\n[X] uppercase done\nplain task\n\n";
        let store = TodoStore::parse(raw);
        assert_eq!(store.len(), 4);
        assert!(!store.tasks()[0].done);
        assert_eq!(store.tasks()[0].text, "buy oat milk");
        assert!(store.tasks()[1].done);
        assert!(store.tasks()[2].done);
        assert!(!store.tasks()[3].done);
        assert_eq!(store.tasks()[3].text, "plain task");

        let serialized = store.serialize();
        let reparsed = TodoStore::parse(&serialized);
        assert_eq!(store, reparsed);
    }

    #[test]
    fn display_order_groups_active_before_done_in_file_order() {
        let store = TodoStore::parse("[x] done 1\n[ ] open 1\n[x] done 2\n[ ] open 2\n");
        assert_eq!(store.display_order(), vec![1, 3, 0, 2]);
    }

    #[test]
    fn sanitize_never_splits_multibyte_utf8() {
        let long = "一".repeat(300);
        let cleaned = sanitize_task_text(&long).expect("non-empty");
        assert!(cleaned.len() <= MAX_TEXT_BYTES);
        assert!(cleaned.chars().all(|c| c == '一'));
    }

    #[test]
    fn atomic_save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("todo-cli-rs-test-{}", std::process::id()));
        let path = dir.join("todo.txt");
        let mut store = TodoStore::new();
        store.add("first task");
        store.add("second task");
        store.set_done(TaskIndex::from_one_based(1).unwrap(), true);
        store.save_atomic(&path).expect("save");
        let loaded = TodoStore::load_from_path(&path).expect("load");
        assert_eq!(store, loaded);
        let _ = fs::remove_dir_all(&dir);
    }
}
