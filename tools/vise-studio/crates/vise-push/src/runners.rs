//! Runner install auto-detection.
//!
//! Identifies Bogdy, VODKA, Tequila, Darner Native, LarpCity, ReVIctory,
//! Anachronic, LMB, Hustler, CoinTosser, LarpSandwich, and custom VISE folders.
//! Raw game directories are refused. Symlinks and reparse points are refused
//! so a junction cannot redirect a push outside the folder the user picked.

use std::fs;
use std::path::{Component, Path, PathBuf};

use vise_studio_api::{RunnerInstallDto, StudioError, StudioResult};

const GAME_EXES: &[&str] = &[
    "gta5.exe",
    "playgtav.exe",
    "gtav.exe",
    "gtavlauncher.exe",
];

/// Scan well-known launcher layouts plus `VISE_PUSH_SCAN_DIRS` (`;`-separated).
pub fn detect_runners() -> Vec<RunnerInstallDto> {
    let mut found = Vec::new();
    let mut seen = Vec::<String>::new();

    let mut push_dir = |dir: &Path| {
        if is_reparse_point(dir) {
            return;
        }
        let Ok(dto) = inspect_runner_dir(dir) else {
            return;
        };
        let key = dto.path.to_ascii_lowercase();
        if seen.iter().any(|p| p == &key) {
            return;
        }
        seen.push(key);
        found.push(dto);
    };

    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let launcher = PathBuf::from(local).join("VIctoryBogdy").join("launcher");
        let versions = launcher.join("versions");
        if versions.is_dir() && !is_reparse_point(&versions) {
            if let Ok(rd) = fs::read_dir(&versions) {
                for entry in rd.flatten() {
                    let child = entry.path();
                    if child.is_dir() && !is_reparse_point(&child) {
                        push_dir(&child);
                    }
                }
            }
        }
    }

    if let Ok(extra) = std::env::var("VISE_PUSH_SCAN_DIRS") {
        for part in extra.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let root = PathBuf::from(trimmed);
            if !root.is_dir() || is_reparse_point(&root) {
                continue;
            }
            push_dir(&root);
            if let Ok(rd) = fs::read_dir(&root) {
                for entry in rd.flatten() {
                    let child = entry.path();
                    if child.is_dir() && !is_reparse_point(&child) {
                        push_dir(&child);
                    }
                }
            }
        }
    }

    found
}

/// Classify one directory. Does not follow the directory if it is a link.
pub fn inspect_runner_dir(dir: &Path) -> StudioResult<RunnerInstallDto> {
    if dir.as_os_str().is_empty() {
        return Err(StudioError::invalid_argument("runner directory is empty"));
    }
    if dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(StudioError::safety_refusal(
            "runner path contains '..' and was refused",
        ));
    }
    let meta = fs::symlink_metadata(dir).map_err(|err| {
        StudioError::io(format!("cannot read runner directory: {err}")).with_path(dir.display().to_string())
    })?;
    if !meta.is_dir() {
        return Err(StudioError::invalid_argument("runner path is not a directory")
            .with_path(dir.display().to_string()));
    }
    if is_reparse_metadata(&meta) {
        return Err(StudioError::safety_refusal(
            "runner directory is a symlink or reparse point",
        )
        .with_path(dir.display().to_string()));
    }

    let names = list_marker_names(dir)?;
    let identity = classify_names(&names);
    let game = names.iter().any(|n| GAME_EXES.iter().any(|g| n == g));
    if game && identity.is_none() {
        return Err(StudioError::safety_refusal(
            "raw game folder refused; pick the runner directory, not the game install",
        )
        .with_path(dir.display().to_string()));
    }
    let Some((runner_id, version_hint)) = identity else {
        return Err(StudioError::not_found(
            "directory is not a known runner or a custom VISE folder",
        )
        .with_path(dir.display().to_string()));
    };

    let version = read_version(dir).unwrap_or(version_hint);
    let path = absolute_lexical(dir);
    Ok(RunnerInstallDto {
        runner_id,
        version,
        path,
        installed: true,
    })
}

fn list_marker_names(dir: &Path) -> StudioResult<Vec<String>> {
    let mut names = Vec::new();
    collect_names(dir, &mut names, 0)?;
    Ok(names)
}

fn collect_names(dir: &Path, out: &mut Vec<String>, depth: u8) -> StudioResult<()> {
    if depth > 2 || is_reparse_point(dir) {
        return Ok(());
    }
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return Ok(()),
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if is_reparse_point(&path) {
            // A marker that is itself a junction is an escape. Ignore it so it
            // cannot impersonate a runner executable outside this tree.
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let low = name.to_ascii_lowercase();
        if path.is_dir() {
            const NEST: &[&str] = &["bin", "native", "amd", "engine", "runtime", "larp"];
            if depth == 0 && NEST.iter().any(|n| *n == low) {
                collect_names(&path, out, depth + 1)?;
            }
            out.push(low);
            continue;
        }
        out.push(low);
    }
    Ok(())
}

fn classify_names(names: &[String]) -> Option<(String, String)> {
    let has = |pred: fn(&str) -> bool| names.iter().any(|n| pred(n));

    if has(|n| n == "larpsandwich.exe") {
        return Some(("larpsandwich".into(), "unknown".into()));
    }
    if has(|n| n == "anachronic.exe") {
        return Some(("anachronic".into(), "unknown".into()));
    }
    if has(|n| n == "leonida larp city.exe" || n == "larpcity.exe" || n == "larpcity") {
        return Some(("larpcity".into(), "unknown".into()));
    }
    if has(|n| {
        (n.starts_with("revictory") && n.ends_with(".exe"))
            || n == "launch-revictory.bat"
            || n == "revictory"
    }) {
        return Some(("revictory".into(), version_from_exe(names, "revictory")));
    }
    if has(|n| n == "darner_native.dll" || n == "darner-native.exe" || n == "darner.exe")
        || (has(|n| n == "render.pack") && names.iter().any(|m| m.starts_with("darner")))
    {
        return Some(("darner-native".into(), version_from_exe(names, "darner")));
    }
    if has(|n| {
        n == "hustler_game.dll"
            || (n.starts_with("hustler") && n.ends_with(".exe") && !n.contains("launcher"))
            || (n.starts_with("fidelity-hustler") && n.ends_with(".exe"))
    }) {
        return Some(("hustler".into(), version_from_exe(names, "hustler")));
    }
    if has(|n| n.starts_with("cointosser") && n.ends_with(".exe") && !n.contains("launcher")) {
        return Some(("cointosser".into(), version_from_exe(names, "cointosser")));
    }
    if has(|n| {
        n == "lmb_native.dll"
            || n == "lmb_game.dll"
            || n == "larpmorebetter_native.dll"
            || n == "larp_native.dll"
            || (n.starts_with("lmb") && n.ends_with(".exe") && !n.contains("launcher"))
            || (n.starts_with("larpmorebetter") && n.ends_with(".exe"))
    }) {
        return Some(("lmb".into(), version_from_exe(names, "lmb")));
    }
    if has(|n| n.starts_with("tequila") && n.ends_with(".exe") && is_runner_exe(n)) {
        return Some(("tequila".into(), version_from_exe(names, "tequila")));
    }
    if has(|n| n.starts_with("vodka") && n.ends_with(".exe") && is_runner_exe(n)) {
        return Some(("vodka".into(), version_from_exe(names, "vodka")));
    }
    if has(|n| {
        n == "bogdy.exe"
            || n == "victorybogdy.exe"
            || (n.starts_with("victory-bogdy") && n.ends_with(".exe") && !n.contains("launcher"))
    }) || (has(|n| n == "config.json") && names.iter().any(|m| m == "versions" || m.contains("bogdy")))
    {
        return Some(("bogdy".into(), version_from_exe(names, "bogdy")));
    }
    if has(|n| {
        n == "vise.ini"
            || n == "vise_core.dll"
            || n == "vise-bundle.json"
            || n == "xinput1_4.dll"
            || n == "mods"
            || n == "packages"
            || n == "presets"
    }) {
        return Some(("custom".into(), "unknown".into()));
    }
    None
}

fn is_runner_exe(name: &str) -> bool {
    !name.contains("launcher")
        && !name.contains("native")
        && !name.contains("setup")
        && !name.contains("crash")
        && !name.contains("update")
}

fn version_from_exe(names: &[String], prefix: &str) -> String {
    for name in names {
        if !name.starts_with(prefix) || !name.ends_with(".exe") {
            continue;
        }
        let stem = &name[..name.len() - 4];
        if let Some(rest) = stem.strip_prefix(prefix) {
            let rest = rest.trim_start_matches(['-', '_', '.']);
            if !rest.is_empty() && rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return rest.to_string();
            }
        }
    }
    "unknown".to_string()
}

fn read_version(dir: &Path) -> Option<String> {
    let bundle = dir.join("vise-bundle.json");
    if bundle.is_file() && !is_reparse_point(&bundle) {
        if let Ok(text) = fs::read_to_string(&bundle) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(v) = value.get("version").and_then(|v| v.as_str()) {
                    let t = v.trim();
                    if !t.is_empty() {
                        return Some(t.to_string());
                    }
                }
            }
        }
    }
    let version_txt = dir.join("version.txt");
    if version_txt.is_file() && !is_reparse_point(&version_txt) {
        if let Ok(text) = fs::read_to_string(&version_txt) {
            let line = text.lines().next().unwrap_or("").trim();
            if !line.is_empty() {
                return Some(line.to_string());
            }
        }
    }
    None
}

fn absolute_lexical(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.display().to_string()
}

pub(crate) fn is_reparse_point(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| is_reparse_metadata(&m))
        .unwrap_or(false)
}

fn is_reparse_metadata(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut f = fs::File::create(path).unwrap();
        writeln!(f, "x").unwrap();
    }

    fn temp_root(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vise-push-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_each_known_runner_and_refuses_a_raw_game_folder() {
        let root = temp_root("runners");
        let cases = [
            ("tequila", "tequila.exe", "tequila"),
            ("vodka", "vodka-1.2.3.exe", "vodka"),
            ("bogdy", "bogdy.exe", "bogdy"),
            ("sandwich", "larpsandwich.exe", "larpsandwich"),
            ("ana", "anachronic.exe", "anachronic"),
            ("city", "leonida larp city.exe", "larpcity"),
            ("rev", "revictory.exe", "revictory"),
            ("hustle", "hustler.exe", "hustler"),
            ("coin", "cointosser.exe", "cointosser"),
            ("lmb", "lmb.exe", "lmb"),
        ];
        for (folder, exe, id) in cases {
            let dir = root.join(folder);
            fs::create_dir_all(&dir).unwrap();
            touch(&dir.join(exe));
            let dto = inspect_runner_dir(&dir).unwrap();
            assert_eq!(dto.runner_id, id, "{folder}");
            assert!(dto.installed);
        }

        let darner = root.join("darner");
        fs::create_dir_all(darner.join("native")).unwrap();
        touch(&darner.join("native").join("darner-native.exe"));
        touch(&darner.join("darner_native.dll"));
        let dto = inspect_runner_dir(&darner).unwrap();
        assert_eq!(dto.runner_id, "darner-native");

        let vodka = inspect_runner_dir(&root.join("vodka")).unwrap();
        assert_eq!(vodka.version, "1.2.3");

        let custom = root.join("custom");
        fs::create_dir_all(custom.join("mods").join("stream")).unwrap();
        touch(&custom.join("vise.ini"));
        let dto = inspect_runner_dir(&custom).unwrap();
        assert_eq!(dto.runner_id, "custom");

        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        touch(&game.join("GTA5.exe"));
        touch(&game.join("update").join("update.rpf"));
        let err = inspect_runner_dir(&game).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::SafetyRefusal);

        let escaped = root.join("custom").join("..").join("game");
        let err = inspect_runner_dir(&escaped).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::SafetyRefusal);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_a_reparse_point_directory() {
        let root = temp_root("reparse");
        let real = root.join("real");
        fs::create_dir_all(&real).unwrap();
        touch(&real.join("tequila.exe"));
        let link = root.join("link");
        let created = {
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_dir(&real, &link)
            }
            #[cfg(not(windows))]
            {
                std::os::unix::fs::symlink(&real, &link)
            }
        };
        if created.is_ok() {
            let err = inspect_runner_dir(&link).unwrap_err();
            assert_eq!(err.kind, vise_studio_api::StudioErrorKind::SafetyRefusal);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_runners_honors_scan_dirs() {
        let root = temp_root("scan");
        let teq = root.join("Teq");
        fs::create_dir_all(&teq).unwrap();
        touch(&teq.join("tequila.exe"));
        std::env::set_var("VISE_PUSH_SCAN_DIRS", root.display().to_string());
        let found = detect_runners();
        std::env::remove_var("VISE_PUSH_SCAN_DIRS");
        assert!(found.iter().any(|d| d.runner_id == "tequila" && d.path.to_ascii_lowercase().contains("teq")));
        let _ = fs::remove_dir_all(&root);
    }
}
