use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use todo_cli_rs::core::cli_cmd::{execute, parse_args};
use todo_cli_rs::core::store::TodoStore;

#[cfg(windows)]
fn resolve_default_store_path() -> PathBuf {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};

    unsafe {
        let mut raw: *mut u16 = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw) == 0
            && !raw.is_null()
        {
            let mut len = 0usize;
            while *raw.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(raw, len);
            let desktop = PathBuf::from(OsString::from_wide(slice));
            CoTaskMemFree(raw.cast());
            return desktop.join("todo.txt");
        }
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        return PathBuf::from(profile).join("Desktop").join("todo.txt");
    }
    PathBuf::from("todo.txt")
}

#[cfg(not(windows))]
fn resolve_default_store_path() -> PathBuf {
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home).join("Desktop").join("todo.txt");
    }
    PathBuf::from("todo.txt")
}

fn resolve_store_path() -> PathBuf {
    if let Ok(custom) = env::var("TODO_CLI_FILE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    resolve_default_store_path()
}

fn main() -> ExitCode {
    let store_path = resolve_store_path();
    let args: Vec<String> = env::args().skip(1).collect();

    let cmd = match parse_args(&args) {
        Ok(c) => c,
        Err(res) => {
            if !res.stdout.is_empty() {
                print!("{}", res.stdout);
            }
            if !res.stderr.is_empty() {
                eprint!("{}", res.stderr);
            }
            return ExitCode::from(res.exit_code);
        }
    };

    let mut store = match TodoStore::load_from_path(&store_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("todo-cli: cannot read store: {err}");
            return ExitCode::from(1);
        }
    };

    let res = execute(cmd, &mut store, &store_path);
    if res.mutated {
        if let Err(err) = store.save_atomic(&store_path) {
            eprintln!("todo-cli: cannot write store: {err}");
            return ExitCode::from(1);
        }
    }

    if !res.stdout.is_empty() {
        print!("{}", res.stdout);
    }
    if !res.stderr.is_empty() {
        eprint!("{}", res.stderr);
    }
    ExitCode::from(res.exit_code)
}
