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

    let (game_dir, preferred) = absorb_saved_runners(&mut push_dir);
    if let Some(game) = game_dir.clone() {
        for dto in &mut found {
            if dto.game_dir.is_none() {
                dto.game_dir = Some(game.clone());
            }
        }
        let key = game.to_ascii_lowercase();
        if !seen.iter().any(|p| p == &key) && !is_reparse_point(Path::new(&game)) {
            seen.push(key);
            found.push(RunnerInstallDto {
                runner_id: "game".into(),
                version: "dir".into(),
                path: game,
                installed: true,
                game_dir: None,
            });
        }
    }
    if let Some(idx) = found.iter().position(|dto| {
        preferred.iter().any(|p| p.eq_ignore_ascii_case(&dto.path))
    }) {
        let item = found.remove(idx);
        found.insert(0, item);
    }

    found
}

/// `%LOCALAPPDATA%\VISE\manager-settings.json` plus vodka / tequila / darner / hustler configs.
/// Returns the saved game directory and the runner paths the user already configured.
fn absorb_saved_runners(push_dir: &mut dyn FnMut(&Path)) -> (Option<String>, Vec<String>) {
    let mut game_dir = None;
    let mut preferred = Vec::new();
    if let Some(path) = manager_settings_path() {
        if let Some((runners, game)) = read_manager_settings(&path) {
            for dir in runners {
                preferred.push(absolute_lexical(&dir));
                push_dir(&dir);
                // A saved root is often the launcher folder; the real install sits one level down
                // (`native`, `amd`, `bin`, …). Inspect those children when the parent is not itself a runner.
                if inspect_runner_dir(&dir).is_err() {
                    if let Ok(rd) = fs::read_dir(&dir) {
                        for entry in rd.flatten().take(48) {
                            let child = entry.path();
                            if child.is_dir() && !is_reparse_point(&child) {
                                push_dir(&child);
                            }
                        }
                    }
                }
            }
            game_dir = game;
        }
    }
    for root in launcher_config_roots() {
        for file in ["launcher-config.json", "config.json", "settings.json"] {
            let path = root.join(file);
            if let Some((dirs, game)) = read_launcher_config(&path) {
                for dir in dirs {
                    preferred.push(absolute_lexical(&dir));
                    push_dir(&dir);
                }
                if game_dir.is_none() {
                    game_dir = game;
                }
            }
        }
    }
    (game_dir, preferred)
}

fn manager_settings_path() -> Option<PathBuf> {
    if let Ok(over) = std::env::var("VISE_MANAGER_SETTINGS") {
        let trimmed = over.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("VISE").join("manager-settings.json"))
}

fn launcher_config_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(extra) = std::env::var("VISE_LAUNCHER_CONFIG_DIRS") {
        for part in extra.split(';') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                roots.push(PathBuf::from(trimmed));
            }
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        let roaming = PathBuf::from(roaming);
        for name in ["app.vodka.launcher", "app.tequila.launcher", "Darner"] {
            roots.push(roaming.join(name));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        for name in ["Hustler", "Darner"] {
            roots.push(local.join(name));
        }
    }
    roots
}

#[derive(serde::Deserialize)]
struct ManagerSettingsLite {
    #[serde(default)]
    game_dir: String,
    /// Manager writes `last_runner`. `selected_runner` is accepted as an alias.
    #[serde(default, alias = "selected_runner")]
    last_runner: String,
    #[serde(default)]
    custom_runners: Vec<String>,
}

fn read_manager_settings(path: &Path) -> Option<(Vec<PathBuf>, Option<String>)> {
    let text = fs::read_to_string(path).ok()?;
    let settings: ManagerSettingsLite = serde_json::from_str(&text).ok()?;
    let mut dirs = Vec::new();
    for item in settings.custom_runners {
        push_saved_path(&item, &mut dirs);
    }
    push_saved_path(&settings.last_runner, &mut dirs);
    let game = saved_directory(&settings.game_dir);
    Some((dirs, game))
}

fn push_saved_path(raw: &str, dirs: &mut Vec<PathBuf>) {
    let Some(path) = absolute_saved_path(raw) else {
        return;
    };
    if path.is_dir() && !is_reparse_point(&path) {
        dirs.push(path);
    }
}

fn saved_directory(raw: &str) -> Option<String> {
    let path = absolute_saved_path(raw)?;
    if !path.is_dir() || is_reparse_point(&path) {
        return None;
    }
    Some(absolute_lexical(&path))
}

fn absolute_saved_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains("..") {
        return None;
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return None;
    }
    Some(path)
}

fn read_launcher_config(path: &Path) -> Option<(Vec<PathBuf>, Option<String>)> {
    if !path.is_file() || is_reparse_point(path) {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > 1024 * 1024 {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut dirs = Vec::new();
    let mut game = None;
    walk_config(&value, 0, &mut dirs, &mut game);
    if dirs.is_empty() && game.is_none() {
        return None;
    }
    Some((dirs, game))
}

fn walk_config(value: &serde_json::Value, depth: u8, dirs: &mut Vec<PathBuf>, game: &mut Option<String>) {
    if depth > 6 {
        return;
    }
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                if is_game_key(key) {
                    if let Some(raw) = child.as_str() {
                        if game.is_none() {
                            *game = saved_directory(raw);
                        }
                    }
                }
                if let Some(raw) = child.as_str() {
                    consider_launcher_string(raw, dirs);
                }
                walk_config(child, depth + 1, dirs, game);
            }
        }
        serde_json::Value::Array(items) => {
            for child in items.iter().take(32) {
                if let Some(raw) = child.as_str() {
                    consider_launcher_string(raw, dirs);
                }
                walk_config(child, depth + 1, dirs, game);
            }
        }
        _ => {}
    }
}

fn is_game_key(key: &str) -> bool {
    matches!(
        key,
        "game_dir" | "gameDir" | "gamePath" | "game_path" | "gtaDir" | "gta_dir"
    )
}

fn consider_launcher_string(raw: &str, dirs: &mut Vec<PathBuf>) {
    let Some(path) = absolute_saved_path(raw) else {
        return;
    };
    let dir = if path.is_file() {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !name.ends_with(".exe") {
            return;
        }
        let Some(parent) = path.parent() else {
            return;
        };
        parent.to_path_buf()
    } else if path.is_dir() {
        path
    } else {
        return;
    };
    if is_reparse_point(&dir) {
        return;
    }
    if dirs.iter().any(|d| d == &dir) {
        return;
    }
    dirs.push(dir);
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
        game_dir: None,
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
    use std::sync::Mutex;

    static DETECT_LOCK: Mutex<()> = Mutex::new(());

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
        let _guard = DETECT_LOCK.lock().unwrap();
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

    #[test]
    fn detect_runners_reads_manager_settings_and_launcher_configs() {
        let _guard = DETECT_LOCK.lock().unwrap();
        let root = temp_root("mgr");
        let custom = root.join("customrun");
        fs::create_dir_all(custom.join("mods").join("stream")).unwrap();
        touch(&custom.join("vise.ini"));
        let game = root.join("gamefiles");
        fs::create_dir_all(&game).unwrap();
        touch(&game.join("vehicles.rpf"));
        let settings = root.join("manager-settings.json");
        fs::write(
            &settings,
            serde_json::json!({
                "custom_runners": [custom],
                "last_runner": custom,
                "game_dir": game,
            })
            .to_string(),
        )
        .unwrap();
        let vodka = root.join("app.vodka.launcher");
        fs::create_dir_all(&vodka).unwrap();
        let vdir = root.join("VodkaRun");
        fs::create_dir_all(&vdir).unwrap();
        touch(&vdir.join("vodka.exe"));
        fs::write(
            vodka.join("launcher-config.json"),
            serde_json::json!({
                "paths": { "larpExe": vdir.join("vodka.exe"), "gameDir": game }
            })
            .to_string(),
        )
        .unwrap();

        std::env::set_var("VISE_MANAGER_SETTINGS", &settings);
        std::env::set_var("VISE_LAUNCHER_CONFIG_DIRS", &vodka);
        let found = detect_runners();
        std::env::remove_var("VISE_MANAGER_SETTINGS");
        std::env::remove_var("VISE_LAUNCHER_CONFIG_DIRS");

        assert!(
            found.iter().any(|d| d.runner_id == "custom"),
            "{found:?}"
        );
        assert!(found.iter().any(|d| d.runner_id == "vodka"), "{found:?}");
        assert!(
            found.iter().any(|d| {
                d.path.eq_ignore_ascii_case(&game.display().to_string())
                    || d.game_dir.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(&game.display().to_string()))
            }),
            "{found:?}"
        );
        assert_eq!(found[0].runner_id, "custom");
        let _ = fs::remove_dir_all(&root);
    }
}
