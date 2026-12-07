//! Line-oriented log file (port of electron/services/logger.ts), so a failed session can be diagnosed afterwards.
//! Appended and flushed per line: a crash keeps everything up to it. Secrets are redacted before anything is
//! written. Same file as the Electron app: <userData>/logs/meetingly.log, rotated at 5 MB, 3 kept.

use regex::Regex;
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEEP_ROTATIONS: u32 = 3;

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Level {
    Debug = 10,
    Info = 20,
    Warn = 30,
    Error = 40,
}

impl Level {
    pub fn parse(s: &str) -> Level {
        match s {
            "debug" => Level::Debug,
            "warn" => Level::Warn,
            "error" => Level::Error,
            _ => Level::Info,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO ",
            Level::Warn => "WARN ",
            Level::Error => "ERROR",
        }
    }
}

pub struct Logger {
    pub file: PathBuf,
    min: Level,
    out: Mutex<Option<(File, u64)>>,
}

static GLOBAL: OnceLock<Logger> = OnceLock::new();

/// Keys and tokens must never reach the log file.
pub fn redact(text: &str) -> String {
    static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        vec![
            (Regex::new(r"\b(sk-[A-Za-z0-9_-]{8})[A-Za-z0-9_-]+").unwrap(), "$1…"),
            (Regex::new(r"\b(igpt_v1_[A-Za-z0-9]{4})[A-Za-z0-9]+").unwrap(), "$1…"),
            (Regex::new(r"(?i)\b(Bearer\s+[A-Za-z0-9_-]{6})[A-Za-z0-9_.-]+").unwrap(), "$1…"),
            (Regex::new(r"(?i)\b(Token\s+[A-Za-z0-9]{6})[A-Za-z0-9]+").unwrap(), "$1…"),
        ]
    });
    let mut out = text.to_string();
    for (re, rep) in RULES.iter() {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

fn rotate(file: &Path) {
    for i in (1..KEEP_ROTATIONS).rev() {
        let from = PathBuf::from(format!("{}.{i}", file.display()));
        if from.exists() {
            let _ = std::fs::rename(&from, format!("{}.{}", file.display(), i + 1));
        }
    }
    if file.exists() {
        let _ = std::fs::rename(file, format!("{}.1", file.display()));
    }
}

fn open(file: &Path, force_rotate: bool) -> Option<(File, u64)> {
    let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    let size = if force_rotate || size >= MAX_BYTES {
        rotate(file);
        0
    } else {
        size
    };
    OpenOptions::new().create(true).append(true).open(file).ok().map(|f| (f, size))
}

impl Logger {
    pub fn new(file: PathBuf, min: Level) -> Logger {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let out = open(&file, false);
        Logger { file, min, out: Mutex::new(out) }
    }

    /// Installs the app-wide logger used by the `log_*` functions.
    pub fn install(self) {
        let _ = GLOBAL.set(self);
    }

    pub fn write(&self, level: Level, scope: &str, message: &str, data: Option<&Value>) {
        if level < self.min {
            return;
        }
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ");
        let extra = match data {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => format!(" {s}"),
            Some(v) => format!(" {v}"),
        };
        let line = redact(&format!("{now} {} [{scope}] {message}{extra}\n", level.label()));
        if cfg!(debug_assertions) {
            print!("{line}");
        }
        let mut out = self.out.lock().unwrap();
        if let Some((f, bytes)) = out.as_mut() {
            if f.write_all(line.as_bytes()).is_ok() {
                *bytes += line.len() as u64;
            }
            if *bytes > MAX_BYTES {
                *out = None;
                *out = open(&self.file, true);
            }
        }
    }
}

pub fn log(level: Level, scope: &str, message: &str, data: Option<&Value>) {
    match GLOBAL.get() {
        Some(l) => l.write(level, scope, message, data),
        None => eprintln!("[{scope}] {message} {}", data.map(|d| d.to_string()).unwrap_or_default()),
    }
}

pub fn log_file() -> Option<PathBuf> {
    GLOBAL.get().map(|l| l.file.clone())
}

#[macro_export]
macro_rules! info {
    ($scope:expr, $($arg:tt)*) => { $crate::logger::log($crate::logger::Level::Info, $scope, &format!($($arg)*), None) };
}
#[macro_export]
macro_rules! warn {
    ($scope:expr, $($arg:tt)*) => { $crate::logger::log($crate::logger::Level::Warn, $scope, &format!($($arg)*), None) };
}
#[macro_export]
macro_rules! error {
    ($scope:expr, $($arg:tt)*) => { $crate::logger::log($crate::logger::Level::Error, $scope, &format!($($arg)*), None) };
}
#[macro_export]
macro_rules! debug {
    ($scope:expr, $($arg:tt)*) => { $crate::logger::log($crate::logger::Level::Debug, $scope, &format!($($arg)*), None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_lines_and_redacts_secrets() {
        let dir = std::env::temp_dir().join(format!("meetingly-log-{}", std::process::id()));
        let file = dir.join("logs").join("meetingly.log");
        let logger = Logger::new(file.clone(), Level::Info);
        logger.write(Level::Info, "test", "key sk-abcdefgh12345678901234 and Bearer abcdef123456789", None);
        logger.write(Level::Debug, "test", "hidden", None);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("[test] key sk-abcdefgh… and Bearer abcdef…"), "{text}");
        assert!(!text.contains("hidden"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
