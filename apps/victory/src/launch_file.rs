//! Opt-in direct play: `<executable-name>.launch` supplies the title and
//! runtime preset only when the executable was started without arguments.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

struct Launch {
    game: PathBuf,
    variables: Vec<(String, String)>,
}

fn parse(text: &str, folder: &Path) -> Result<Launch> {
    let mut game = None;
    let mut variables = Vec::new();
    for (line, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let raw = raw.trim();
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        let (name, value) = raw.split_once('=')
            .with_context(|| format!("launch file line {}: expected NAME=value", line + 1))?;
        let (name, value) = (name.trim(), value.trim());
        if name == "GAME" {
            if game.is_some() || value.is_empty() {
                bail!("launch file must name GAME exactly once, with a nonempty path");
            }
            let path = PathBuf::from(value);
            game = Some(if path.is_absolute() { path } else { folder.join(path) });
        } else if name.starts_with("VICTORY_") && name.len() > 8
            && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            if value.contains('\0') {
                bail!("launch file contains a NUL value for {name}");
            }
            variables.push((name.to_owned(), value.to_owned()));
        } else {
            bail!("unsupported launch file key: {name}");
        }
    }
    Ok(Launch { game: game.context("launch file has no GAME path")?, variables })
}

/// Called before logging/settings start threads. The renderer and the title
/// run in this executable's process; no command shell or launcher child.
pub(crate) fn apply() -> Result<Option<PathBuf>> {
    // Diagnostics audio recorders intentionally restart this executable
    // without arguments. Preserve their internal mode and inherited paths.
    if std::env::args_os().nth(1).is_some()
        || std::env::var_os("VICTORY_AUDIO_CAPTURE_OF").is_some()
        || std::env::var_os("VICTORY_RELAUNCHED_FROM").is_some()
    {
        return Ok(None);
    }
    let executable = std::env::current_exe()?;
    let file = executable.with_extension("launch");
    if !file.exists() {
        return Ok(None);
    }
    let folder = executable.parent().context("play executable has no parent folder")?;
    let text = std::fs::read_to_string(&file)
        .with_context(|| format!("reading {}", file.display()))?;
    let launch = parse(&text, folder)?;
    if !launch.game.is_file() {
        bail!("game executable not found: {} (configured in {})", launch.game.display(), file.display());
    }
    std::env::set_current_dir(folder)?;
    // Match Play-Neptune.cmd: clear only our runtime switches, preserving
    // the manager's other environment variables, then apply the preset.
    let old: Vec<_> = std::env::vars_os().map(|(name, _)| name)
        .filter(|name| name.to_string_lossy().to_ascii_uppercase().starts_with("VICTORY_"))
        .collect();
    // SAFETY: the first action in main, before any threads are created.
    unsafe {
        for name in old {
            std::env::remove_var(name);
        }
        for (name, value) in launch.variables {
            std::env::set_var(name, value);
        }
    }
    Ok(Some(launch.game))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_preserves_paths_spaces_and_equals_in_values() {
        let base = Path::new("runtime");
        let launch = parse("\u{feff}# preset\nGAME=My Game/game.exe\nVICTORY_CACHE_DIR=cache folder\nVICTORY_LOG=module=info\n", base).unwrap();
        assert_eq!(launch.game, base.join("My Game/game.exe"));
        assert_eq!(launch.variables, [("VICTORY_CACHE_DIR".into(), "cache folder".into()), ("VICTORY_LOG".into(), "module=info".into())]);
    }

    #[test]
    fn malformed_presets_fail_before_environment_changes() {
        for text in ["", "GAME=", "GAME=a\nGAME=b", "GAME=a\nPATH=b", "GAME=a\nbroken", "GAME=a\nVICTORY_=b", "GAME=a\nVICTORY_X=bad\0value"] {
            assert!(parse(text, Path::new("runtime")).is_err(), "{text:?}");
        }
    }
}
