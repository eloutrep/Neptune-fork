//! (Neptune) The in-game settings panel: graphics and loading choices the
//! player can change without editing environment variables. F10 (or the
//! controller's View + Menu together) shows and hides it; Up/Down pick a line,
//! Left/Right change it, Enter (or A) saves, Esc (or B) closes. While it is
//! shown the title gets no keys and no pad buttons.
//!
//! The choices are `VICTORY_*` switches written to `victory-settings.txt`
//! beside `victory.exe` (one `NAME=value` a line) and read at the next start
//! by the app (`apps/victory` `settings`), which sets each one the
//! environment does not set already: a run that names a switch itself (the
//! measured runs, `tools/play-zm.ps1`) keeps it, and `VICTORY_SETTINGS=0`
//! leaves the file out altogether. Every switch here is read once at start,
//! so a change shows after a restart; the panel says which differ from what
//! runs now.
//!
//! Drawn by `crate::host::overlay` on the swap chain's buffer before each
//! present.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

/// One line of the panel: a switch and its choices (value, shown as).
pub struct Setting {
    pub name: &'static str,
    pub label: &'static str,
    /// `(value, shown as)`; an empty value removes the switch from the file
    /// (the build's default).
    pub choices: &'static [(&'static str, &'static str)],
}

/// What the panel offers, in its order.
pub const SETTINGS: &[Setting] = &[
    Setting {
        name: "VICTORY_CONSOLE",
        label: "CONSOLE PROFILE",
        choices: &[("series-s", "SERIES S 1080P"), ("", "SERIES X 4K")],
    },
    Setting {
        name: "VICTORY_BVH_BUILDER",
        label: "RAY TRACING",
        choices: &[("", "OFF"), ("1", "ON")],
    },
    Setting {
        name: "VICTORY_FSR_DLL",
        label: "UPSCALER",
        choices: &[("", "GAME FSR 4"), ("fsr\\amd_fidelityfx_upscaler_dx12.dll", "PC FSR DLL")],
    },
    Setting {
        name: "VICTORY_AMBIENT",
        label: "AMBIENT LIGHT ESTIMATE",
        choices: &[("0", "OFF"), ("0.5", "0.5"), ("0.8", "0.8"), ("1", "1.0")],
    },
    Setting {
        name: "VICTORY_AMBIENT_AIR",
        label: "HAZE LIMIT",
        choices: &[("", "GAME"), ("1", "1.0"), ("1.5", "1.5"), ("2", "2.0")],
    },
    Setting {
        name: "VICTORY_TEXTURE_HASH_EVERY",
        label: "TEXTURE RECHECK FRAMES",
        choices: &[("8", "8"), ("16", "16"), ("", "32"), ("64", "64")],
    },
    Setting {
        name: "VICTORY_LOADING_TEXTURES_MS",
        label: "LOADING SCREEN TEXTURES MS",
        choices: &[("0", "OFF"), ("100", "100"), ("", "200"), ("400", "400")],
    },
    Setting {
        name: "VICTORY_FRAME_LATENCY",
        label: "FRAMES QUEUED",
        choices: &[("1", "1"), ("", "2"), ("3", "3")],
    },
    Setting {
        name: "VICTORY_TEARING",
        label: "TEARING",
        choices: &[("", "ON"), ("0", "OFF")],
    },
];

/// Lines shown under the settings that cannot be chosen.
pub const NOTES: &[&str] = &["FRAME GENERATION: NOT ON RTX 30 CARDS"];

/// The settings file beside the running exe.
pub fn file() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("victory-settings.txt"))
}

/// `NAME=value` lines of `text`, in order, the last of a name winning.
pub fn parse(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((name, value)) = line.split_once('=') else { continue };
        let (name, value) = (name.trim(), value.trim());
        if !name.starts_with("VICTORY_") || !name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
            continue;
        }
        out.retain(|(n, _)| n != name);
        out.push((name.to_owned(), value.to_owned()));
    }
    out
}

/// The choice of `setting` that `value` is (the build's default, `""`, when
/// none matches or there is no value).
fn choice_of(setting: &Setting, value: Option<&str>) -> usize {
    let value = value.unwrap_or("");
    setting
        .choices
        .iter()
        .position(|(v, _)| *v == value)
        .or_else(|| setting.choices.iter().position(|(v, _)| v.is_empty()))
        .unwrap_or(0)
}

/// What the panel shows and the player has chosen.
struct Panel {
    /// The choice of each setting the process runs with (its environment).
    running: Vec<usize>,
    /// The choice of each setting as the panel stands.
    chosen: Vec<usize>,
    /// The line picked.
    at: usize,
    /// A word after the last save or failure.
    status: String,
}

fn panel() -> &'static Mutex<Panel> {
    static PANEL: OnceLock<Mutex<Panel>> = OnceLock::new();
    PANEL.get_or_init(|| {
        let running: Vec<usize> =
            SETTINGS.iter().map(|s| choice_of(s, std::env::var(s.name).ok().as_deref())).collect();
        // What the file holds, else what runs.
        let saved = file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| parse(&t)).unwrap_or_default();
        let chosen = SETTINGS
            .iter()
            .zip(&running)
            .map(|(s, &run)| saved.iter().find(|(n, _)| n == s.name).map_or(run, |(_, v)| choice_of(s, Some(v))))
            .collect();
        Mutex::new(Panel { running, chosen, at: 0, status: String::new() })
    })
}

static SHOWN: AtomicBool = AtomicBool::new(false);
/// Bumped at every change, so the overlay knows to paint again.
static VERSION: AtomicU32 = AtomicU32::new(1);

/// Whether the panel is shown: the title then gets no input.
pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// The panel's look changed this many times (the overlay paints again when
/// it differs from what it painted).
pub fn version() -> u32 {
    VERSION.load(Ordering::Relaxed)
}

/// A command for the panel, from the keyboard or a pad.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Toggle,
    Up,
    Down,
    Left,
    Right,
    Save,
    Close,
}

/// Runs a command.
pub fn command(c: Command) {
    if c == Command::Toggle {
        SHOWN.fetch_xor(true, Ordering::Relaxed);
        VERSION.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if !shown() {
        return;
    }
    let mut p = panel().lock().unwrap_or_else(|e| e.into_inner());
    let lines = SETTINGS.len();
    match c {
        Command::Up => p.at = (p.at + lines - 1) % lines,
        Command::Down => p.at = (p.at + 1) % lines,
        Command::Left | Command::Right => {
            let at = p.at;
            let n = SETTINGS[at].choices.len();
            p.chosen[at] = if c == Command::Left { (p.chosen[at] + n - 1) % n } else { (p.chosen[at] + 1) % n };
            p.status.clear();
        }
        Command::Save => p.status = save(&p.chosen),
        Command::Close => {
            SHOWN.store(false, Ordering::Relaxed);
        }
        Command::Toggle => {}
    }
    drop(p);
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Writes the choices: the switches the panel does not offer are kept as
/// the file has them.
fn save(chosen: &[usize]) -> String {
    let Some(path) = file() else { return "NOT SAVED: NO FOLDER".into() };
    let old = std::fs::read_to_string(&path).map(|t| parse(&t)).unwrap_or_default();
    let mut text = String::from("# VIctory settings (the in-game panel, F10). NAME=value, read at start.\n");
    for (name, value) in old.iter().filter(|(n, _)| SETTINGS.iter().all(|s| s.name != n)) {
        text.push_str(&format!("{name}={value}\n"));
    }
    for (s, &c) in SETTINGS.iter().zip(chosen) {
        let value = s.choices[c].0;
        if !value.is_empty() {
            text.push_str(&format!("{}={value}\n", s.name));
        }
    }
    match std::fs::write(&path, text) {
        Ok(()) => {
            tracing::info!(file = %path.display(), "settings saved (the in-game panel); they apply at the next start");
            "SAVED. RESTART THE GAME TO APPLY.".into()
        }
        Err(e) => {
            tracing::warn!(error = %e, file = %path.display(), "settings not saved");
            "NOT SAVED: CANNOT WRITE THE FILE".into()
        }
    }
}

/// The panel's text: a title, a line per setting (`>` before the picked one,
/// `*` after one that differs from what runs), the notes, the keys, the
/// status; and the index of the picked line.
pub fn lines() -> (Vec<String>, usize) {
    let p = panel().lock().unwrap_or_else(|e| e.into_inner());
    let mut out = vec!["VICTORY SETTINGS (F10)".to_owned(), String::new()];
    for (i, s) in SETTINGS.iter().enumerate() {
        let mark = if i == p.at { '>' } else { ' ' };
        let changed = if p.chosen[i] == p.running[i] { ' ' } else { '*' };
        out.push(format!("{mark} {:<27}< {} >{changed}", s.label, s.choices[p.chosen[i]].1));
    }
    out.push(String::new());
    out.extend(NOTES.iter().map(|n| (*n).to_owned()));
    out.push("UP/DOWN PICK  LEFT/RIGHT CHANGE  ENTER SAVE".to_owned());
    out.push("ESC CLOSE   * = APPLIES AFTER A RESTART".to_owned());
    out.push(p.status.clone());
    (out, 2 + p.at)
}

/// The keyboard, read at each present while one of our windows is in front:
/// F10 toggles; the arrows, Enter and Esc drive the panel while it is shown.
#[cfg(windows)]
pub fn poll_keys() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_F10, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    const KEYS: [(u16, Command); 7] = [
        (VK_F10, Command::Toggle),
        (VK_UP, Command::Up),
        (VK_DOWN, Command::Down),
        (VK_LEFT, Command::Left),
        (VK_RIGHT, Command::Right),
        (VK_RETURN, Command::Save),
        (VK_ESCAPE, Command::Close),
    ];
    static DOWN: AtomicU32 = AtomicU32::new(0);
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    let ours = process == std::process::id();
    let mut now = 0u32;
    for (i, &(vk, _)) in KEYS.iter().enumerate() {
        // SAFETY: a plain query.
        if ours && unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            now |= 1 << i;
        }
    }
    let pressed = now & !DOWN.swap(now, Ordering::Relaxed);
    for (i, &(_, c)) in KEYS.iter().enumerate() {
        if pressed & (1 << i) != 0 && (c == Command::Toggle || shown()) {
            command(c);
        }
    }
}

/// Pad buttons for the panel (the gamepad bits of `gameinput`, passed in so
/// this crate need not know them): `toggle` (View and Menu held together),
/// then up, down, left, right, save (A), close (B). Called with each pad
/// reading; acts on presses only.
pub fn pad(held: [bool; 7]) {
    static DOWN: AtomicU32 = AtomicU32::new(0);
    let now = held.iter().enumerate().fold(0u32, |all, (i, &h)| all | (u32::from(h) << i));
    let pressed = now & !DOWN.swap(now, Ordering::Relaxed);
    const ORDER: [Command; 7] =
        [Command::Toggle, Command::Up, Command::Down, Command::Left, Command::Right, Command::Save, Command::Close];
    for (i, &c) in ORDER.iter().enumerate() {
        if pressed & (1 << i) != 0 && (c == Command::Toggle || shown()) {
            command(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read_line_by_line_the_last_winning() {
        let got = parse("# note\nVICTORY_A=1\n  VICTORY_B = x y \nnot=this\nvictory_lower=1\nVICTORY_A=2\n\n");
        assert_eq!(got, vec![("VICTORY_B".to_owned(), "x y".to_owned()), ("VICTORY_A".to_owned(), "2".to_owned())]);
    }

    #[test]
    fn values_pick_their_choice_or_the_default() {
        let s = &SETTINGS[5]; // texture recheck: default "" = 32
        assert_eq!(s.choices[choice_of(s, Some("8"))].1, "8");
        assert_eq!(s.choices[choice_of(s, None)].1, "32");
        assert_eq!(s.choices[choice_of(s, Some("999"))].1, "32");
    }

    #[test]
    fn every_setting_has_choices_and_a_known_name() {
        for s in SETTINGS {
            assert!(s.name.starts_with("VICTORY_"));
            assert!(!s.choices.is_empty(), "{}", s.name);
            assert!(s.label.len() <= 27, "{}", s.label);
        }
    }
}
