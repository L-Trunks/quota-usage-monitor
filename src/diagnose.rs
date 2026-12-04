use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

struct DiagnoseState {
    file: Mutex<File>,
}

static DIAGNOSE_STATE: OnceLock<DiagnoseState> = OnceLock::new();

pub fn init() -> Result<PathBuf, String> {
    let path = std::env::temp_dir().join("quota-usage.log");
    let relaunched = std::env::var_os("QUOTA_USAGE_RELAUNCH").is_some()
        || std::env::var_os("CODEX_USAGE_RELAUNCH").is_some();
    let mut options = OpenOptions::new();
    options.create(true).write(true);
    if relaunched {
        options.append(true);
    } else {
        options.truncate(true);
    }
    let file = options
        .open(&path)
        .map_err(|e| format!("Unable to open diagnostic log file {}: {e}", path.display()))?;

    let _ = DIAGNOSE_STATE.set(DiagnoseState {
        file: Mutex::new(file),
    });

    log(format!("diagnostic logging enabled; relaunched={relaunched}"));
    Ok(path)
}

pub fn is_enabled() -> bool {
    DIAGNOSE_STATE.get().is_some()
}

pub fn log(message: impl AsRef<str>) {
    let Some(state) = DIAGNOSE_STATE.get() else {
        return;
    };

    if let Ok(mut file) = state.file.lock() {
        write_line(&mut file, message.as_ref());
    }
}

// Normal startup keeps verbose diagnostics off. Persist only recovery events.
pub fn recovery(message: impl AsRef<str>) {
    if is_enabled() { return log(message); }
    let path = std::env::temp_dir().join("quota-usage.log");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        write_line(&mut file, message.as_ref());
    }
}

fn write_line(file: &mut File, message: &str) {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);

    let _ = writeln!(file, "[{timestamp}] {message}");
    let _ = file.flush();
}

pub fn log_error(context: &str, error: impl std::fmt::Display) {
    log(format!("{context}: {error}"));
}
