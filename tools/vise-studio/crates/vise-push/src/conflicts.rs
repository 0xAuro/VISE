//! Loose-asset conflict report using VISE VFS priority.
//!
//! Enabled `addon/` files beat loose `mods/stream/` files, which beat stock.
//! Anything under a `.disabled` directory (or a `*.disabled` file) is ignored
//! for that ordering. `mods/textures/**/*.dgtex` is a DirectStorage override
//! and counts as a loose claim on the stem.

use std::fs;
use std::path::Path;

use vise_studio_api::ConflictStatus;

use crate::runners::is_reparse_point;

/// Where an enabled copy of `asset_stem` lives.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Addon,
    Stream,
    Texture,
}

/// Report how `asset_stem` (no extension) resolves inside `runner_root`.
///
/// * `Added` — the winning enabled file is under `addon/` and nothing else enabled claims it.
/// * `Modified` — the winner is `mods/stream` (outside addon) or `mods/textures/*.dgtex`.
/// * `Conflict` — two enabled layers claim the same stem (`addon/` still wins at runtime).
/// * `Removed` — the stem exists only under `.disabled` (those copies do not override stock).
/// * `Clean` — no loose copy; stock (or absence) stands.
pub fn check_conflicts(runner_root: &Path, asset_stem: &str) -> ConflictStatus {
    let stem = asset_stem.trim();
    if stem.is_empty() || stem.contains(['/', '\\', '.']) {
        return ConflictStatus::Clean;
    }
    let stem_l = stem.to_ascii_lowercase();

    let mut addon = false;
    let mut stream = false;
    let mut texture = false;
    let mut disabled_only = false;

    let stream_root = runner_root.join("mods").join("stream");
    walk(&stream_root, &stem_l, false, &mut |layer, disabled| {
        if disabled {
            disabled_only = true;
        } else {
            match layer {
                Layer::Addon => addon = true,
                Layer::Stream => stream = true,
                Layer::Texture => {}
            }
        }
    });

    let tex_root = runner_root.join("mods").join("textures");
    walk(&tex_root, &stem_l, true, &mut |layer, disabled| {
        if disabled {
            disabled_only = true;
        } else if layer == Layer::Texture {
            texture = true;
        }
    });

    let enabled = [addon, stream, texture].iter().filter(|v| **v).count();
    if enabled >= 2 {
        return ConflictStatus::Conflict;
    }
    if addon {
        return ConflictStatus::Added;
    }
    if stream || texture {
        return ConflictStatus::Modified;
    }
    if disabled_only {
        return ConflictStatus::Removed;
    }
    ConflictStatus::Clean
}

fn walk(root: &Path, stem: &str, textures: bool, visit: &mut dyn FnMut(Layer, bool)) {
    if !root.exists() || is_reparse_point(root) {
        return;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if is_reparse_point(&dir) {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if is_reparse_point(&path) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.starts_with('.') && name != ".disabled" && path.is_dir() {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !file_matches(&path, stem, textures) {
                continue;
            }
            let disabled = path_is_disabled(&path, root);
            let layer = if textures {
                Layer::Texture
            } else if path_has_addon(&path, root) {
                Layer::Addon
            } else {
                Layer::Stream
            };
            visit(layer, disabled);
        }
    }
}

fn file_matches(path: &Path, stem: &str, textures: bool) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let low = name.to_ascii_lowercase();
    if low.ends_with(".disabled") {
        let stripped = low.trim_end_matches(".disabled");
        return stem_of(stripped, textures) == stem;
    }
    stem_of(&low, textures) == stem
}

fn stem_of(filename: &str, textures: bool) -> &str {
    if textures {
        return filename
            .strip_suffix(".dgtex")
            .unwrap_or("");
    }
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !ext.is_empty() && ext != "dgtex" => stem,
        _ => "",
    }
}

fn path_is_disabled(path: &Path, root: &Path) -> bool {
    let rel = relative_parts(path, root);
    if rel.iter().any(|p| p == ".disabled") {
        return true;
    }
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".disabled"))
}

fn path_has_addon(path: &Path, root: &Path) -> bool {
    relative_parts(path, root)
        .iter()
        .any(|p| p.eq_ignore_ascii_case("addon"))
}

fn relative_parts(path: &Path, root: &Path) -> Vec<String> {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .filter_map(|c| c.as_os_str().to_str().map(|s| s.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = fs::File::create(path).unwrap();
        writeln!(f, "asset").unwrap();
    }

    #[test]
    fn priority_addon_over_stream_over_stock_and_disabled_ignored() {
        let root = std::env::temp_dir().join(format!("vise-push-conf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        assert_eq!(check_conflicts(&root, "adder"), ConflictStatus::Clean);

        touch(&root.join("mods/stream/.disabled/adder.zdr"));
        assert_eq!(check_conflicts(&root, "adder"), ConflictStatus::Removed);

        touch(&root.join("mods/stream/adder.zdr"));
        assert_eq!(check_conflicts(&root, "adder"), ConflictStatus::Modified);

        touch(&root.join("mods/stream/cars/addon/adder.zft"));
        assert_eq!(check_conflicts(&root, "adder"), ConflictStatus::Conflict);

        let _ = fs::remove_dir_all(root.join("mods/stream/adder.zdr"));
        fs::remove_file(root.join("mods/stream/adder.zdr")).unwrap();
        assert_eq!(check_conflicts(&root, "adder"), ConflictStatus::Added);

        touch(&root.join("mods/textures/vehicles/comet.dgtex"));
        assert_eq!(check_conflicts(&root, "comet"), ConflictStatus::Modified);
        // a disabled dgtex does not count
        touch(&root.join("mods/textures/.disabled/bison.dgtex"));
        assert_eq!(check_conflicts(&root, "bison"), ConflictStatus::Removed);
        assert_eq!(check_conflicts(&root, "stock_only"), ConflictStatus::Clean);

        let _ = fs::remove_dir_all(&root);
    }
}
