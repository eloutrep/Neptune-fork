//! (Neptune) The in-game settings panel's file (`victory-settings.txt` beside
//! `victory.exe`, written by `victory_gpu::settings`): applied at start, before
//! anything reads a switch. A switch the environment sets already keeps its
//! value (the measured runs name theirs); `VICTORY_SETTINGS=0` leaves the
//! file out.

use std::path::{Path, PathBuf};

use crate::Console;

/// What [`apply`] did: the file, the switches set from it, those the
/// environment kept.
pub(crate) struct Applied {
    file: Option<PathBuf>,
    set: Vec<(String, String)>,
    kept: Vec<String>,
}

/// Reads the file and sets the switches it names that the environment does
/// not. Call first thing in `main`, while the process has one thread.
pub(crate) fn apply() -> Applied {
    let mut applied = Applied { file: None, set: Vec::new(), kept: Vec::new() };
    if std::env::var_os("VICTORY_SETTINGS").is_some_and(|v| v == "0") {
        return applied;
    }
    let Some(file) = victory_gpu::settings::file() else { return applied };
    let Ok(text) = std::fs::read_to_string(&file) else { return applied };
    let base = file.parent().map(Path::to_path_buf);
    for (name, value) in victory_gpu::settings::parse(&text) {
        if std::env::var_os(&name).is_some() {
            applied.kept.push(name);
            continue;
        }
        // A DLL path relative to the file's folder.
        let value = if name == "VICTORY_FSR_DLL" && !value.is_empty() && Path::new(&value).is_relative() {
            base.as_ref().map_or(value.clone(), |b| b.join(&value).to_string_lossy().into_owned())
        } else {
            value
        };
        // SAFETY: called at the start of `main`, before any thread exists.
        unsafe { std::env::set_var(&name, &value) };
        applied.set.push((name, value));
    }
    applied.file = Some(file);
    applied
}

/// Logs what [`apply`] did (once logging is up).
pub(crate) fn log(applied: &Applied) {
    if let Some(file) = &applied.file {
        let set: Vec<String> = applied.set.iter().map(|(n, v)| format!("{n}={v}")).collect();
        eprintln!(
            "VIctory: settings file {} applied (the in-game panel, F10): set {}; kept from the environment {}",
            file.display(),
            if set.is_empty() { "-".to_owned() } else { set.join(" ") },
            if applied.kept.is_empty() { "-".to_owned() } else { applied.kept.join(" ") }
        );
    }
}

/// The console model: the command line's, else `VICTORY_CONSOLE`, else
/// Series X. Written back to `VICTORY_CONSOLE` so the panel shows what runs.
pub(crate) fn console(asked: Option<Console>) -> Console {
    let console = asked.unwrap_or_else(|| {
        match std::env::var("VICTORY_CONSOLE").ok().as_deref().map(str::trim) {
            Some("series-s") => Console::SeriesS,
            _ => Console::SeriesX,
        }
    });
    // SAFETY: before the title runs and before our own threads read it
    // (the panel reads it at its first use, after the first present).
    unsafe {
        match console {
            Console::SeriesS => std::env::set_var("VICTORY_CONSOLE", "series-s"),
            Console::SeriesX => std::env::remove_var("VICTORY_CONSOLE"),
        }
    }
    console
}
