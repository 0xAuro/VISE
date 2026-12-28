//! Atomic loose-file install under a runner tree.
//!
//! Writes are limited to `mods/stream/`, `mods/textures/`, `packages/`, and
//! `presets/`. `.rpf` payloads and `..` segments are refused. A slot the game
//! has already loaded (`live_loaded`) is reported as `skipped_loaded` and the
//! disk is left untouched.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use vise_studio_api::{PushResultDto, StudioError, StudioResult};

use crate::runners::is_reparse_point;

const ALLOWED_ROOTS: &[&str] = &["mods/stream", "mods/textures", "packages", "presets"];

pub fn push_loose_file(
    runner_root: &Path,
    rel_target: &str,
    bytes: &[u8],
    live_loaded: bool,
) -> StudioResult<PushResultDto> {
    if is_reparse_point(runner_root) {
        return Err(StudioError::safety_refusal(
            "runner root is a symlink or reparse point",
        ));
    }
    let rel = normalize_rel(rel_target)?;
    if live_loaded {
        return Ok(PushResultDto {
            ok: false,
            written: Vec::new(),
            skipped: vec![rel],
            errors: vec!["skipped_loaded".to_string()],
        });
    }

    let dest = runner_root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    if dest.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(StudioError::safety_refusal("resolved path escaped the runner root"));
    }
    let parent = dest.parent().ok_or_else(|| {
        StudioError::invalid_argument("target has no parent directory").with_path(rel.clone())
    })?;
    ensure_real_dirs(runner_root, parent)?;
    if dest.exists() && is_reparse_point(&dest) {
        return Err(StudioError::safety_refusal("refusing to replace a reparse point").with_path(rel));
    }

    let tmp_name = format!(
        ".{}.vise-push.tmp",
        dest.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("asset")
    );
    let tmp = parent.join(tmp_name);
    write_atomic(&tmp, &dest, bytes).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        StudioError::io(err.to_string()).with_path(rel.clone())
    })?;

    Ok(PushResultDto {
        ok: true,
        written: vec![rel],
        skipped: Vec::new(),
        errors: Vec::new(),
    })
}

fn normalize_rel(raw: &str) -> StudioResult<String> {
    let raw = raw.trim().replace('\\', "/");
    if raw.is_empty() {
        return Err(StudioError::invalid_argument("target path is empty"));
    }
    if raw.starts_with('/') || raw.chars().nth(1) == Some(':') {
        return Err(StudioError::safety_refusal("absolute target paths are refused"));
    }
    let mut parts = Vec::new();
    for part in raw.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\0') {
            return Err(StudioError::safety_refusal(
                "path traversal in the push target was refused",
            ));
        }
        parts.push(part);
    }
    if parts.len() < 2 {
        return Err(StudioError::invalid_argument(
            "target must be a file under mods/stream, mods/textures, packages, or presets",
        ));
    }
    let joined = parts.join("/");
    let lower = joined.to_ascii_lowercase();
    if lower.ends_with(".rpf") || lower.split('/').any(|p| p.ends_with(".rpf")) {
        return Err(StudioError::safety_refusal(
            "refusing to write an .rpf archive; VISE mounts loose files only",
        ));
    }
    let allowed = ALLOWED_ROOTS.iter().any(|root| {
        lower.starts_with(&format!("{root}/")) && lower.len() > root.len() + 1
    });
    if !allowed {
        return Err(StudioError::safety_refusal(
            "push target must live under mods/stream/, mods/textures/, packages/, or presets/",
        ));
    }
    Ok(joined)
}

fn ensure_real_dirs(root: &Path, dir: &Path) -> StudioResult<()> {
    let mut cur = PathBuf::new();
    let root_comps: Vec<_> = root.components().collect();
    for (i, comp) in dir.components().enumerate() {
        if matches!(comp, Component::ParentDir) {
            return Err(StudioError::safety_refusal("parent segment in destination"));
        }
        cur.push(comp);
        if i < root_comps.len() {
            continue;
        }
        if cur.exists() {
            if is_reparse_point(&cur) {
                return Err(StudioError::safety_refusal(
                    "a directory on the destination path is a reparse point",
                ));
            }
            continue;
        }
        fs::create_dir(&cur).map_err(|err| StudioError::io(err.to_string()))?;
    }
    Ok(())
}

fn write_atomic(tmp: &Path, dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    {
        let mut file = File::create(tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    replace_file(tmp, dest)?;
    Ok(())
}

fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn MoveFileExW(existing: *const u16, new_name: *const u16, flags: u32) -> i32;
        }
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
        fn wide(path: &Path) -> Vec<u16> {
            path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
        }
        let from_w = wide(from);
        let to_w = wide(to);
        let ok = unsafe {
            MoveFileExW(
                from_w.as_ptr(),
                to_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_loaded_does_not_touch_disk_and_rpf_is_refused() {
        let root = std::env::temp_dir().join(format!("vise-push-inst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let skipped = push_loose_file(&root, "mods/stream/adder.zdr", b"NEW", true).unwrap();
        assert!(!skipped.ok);
        assert!(skipped.errors.iter().any(|e| e == "skipped_loaded"));
        assert!(skipped.written.is_empty());
        assert!(!root.join("mods/stream/adder.zdr").exists());
        assert!(!root.join("mods").exists());

        let err = push_loose_file(&root, "mods/stream/update.rpf", b"nope", false).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::SafetyRefusal);
        let err = push_loose_file(&root, "mods/stream/../evil.zdr", b"nope", false).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::SafetyRefusal);
        assert!(!root.join("evil.zdr").exists());

        let ok = push_loose_file(&root, "mods/stream/adder.zdr", b"hello-vise", false).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.written, vec!["mods/stream/adder.zdr".to_string()]);
        assert_eq!(fs::read(root.join("mods/stream/adder.zdr")).unwrap(), b"hello-vise");
        // overwrite stays atomic: bytes match, no temp leftover
        let ok = push_loose_file(&root, "mods/textures/adder.dgtex", b"tex", false).unwrap();
        assert!(ok.ok);
        assert_eq!(fs::read(root.join("mods/textures/adder.dgtex")).unwrap(), b"tex");
        assert!(fs::read_dir(root.join("mods/stream"))
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains("vise-push.tmp")));

        let _ = fs::remove_dir_all(&root);
    }
}
