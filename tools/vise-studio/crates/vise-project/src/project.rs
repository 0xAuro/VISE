//! Studio workspace rooted at a directory that holds `project.viseproj`.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::api::{PackageSpecDto, StudioProjectDto};
use crate::history::{StudioEdit, UndoStack};

pub const PROJECT_FILE: &str = "project.viseproj";

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub type ProjectResult<T> = Result<T, ProjectError>;

#[derive(Debug)]
pub struct StudioProject {
    root: PathBuf,
    dto: StudioProjectDto,
    dirty: BTreeSet<String>,
    pub history: UndoStack<StudioEdit>,
}

impl StudioProject {
    pub fn create(root: impl AsRef<Path>, name: impl Into<String>) -> ProjectResult<Self> {
        let root = root.as_ref();
        fs::create_dir_all(root)?;
        let root = canonical_dir(root)?;
        reject_reparse(&root)?;
        let dto = StudioProjectDto {
            name: name.into(),
            root: path_to_string(&root),
            packages: Vec::new(),
            active_runner: None,
        };
        let project = Self {
            root,
            dto,
            dirty: BTreeSet::new(),
            history: UndoStack::default(),
        };
        project.ensure_layout()?;
        project.save_manifest()?;
        Ok(project)
    }

    pub fn open(root: impl AsRef<Path>) -> ProjectResult<Self> {
        let root = canonical_dir(root.as_ref())?;
        reject_reparse(&root)?;
        let manifest_path = root.join(PROJECT_FILE);
        reject_reparse(&manifest_path)?;
        let text = fs::read_to_string(&manifest_path)?;
        let dto: StudioProjectDto = serde_json::from_str(&text)
            .map_err(|e| ProjectError::Message(format!("project.viseproj: {e}")))?;
        let mut project = Self {
            root,
            dto,
            dirty: BTreeSet::new(),
            history: UndoStack::default(),
        };
        project.dto.root = path_to_string(&project.root);
        project.ensure_layout()?;
        Ok(project)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> &str {
        &self.dto.name
    }

    pub fn dto(&self) -> &StudioProjectDto {
        &self.dto
    }

    pub fn dirty(&self) -> &BTreeSet<String> {
        &self.dirty
    }

    pub fn set_active_runner(&mut self, runner: Option<String>) {
        self.dto.active_runner = runner;
    }

    pub fn add_package(&mut self, spec: PackageSpecDto) {
        self.dto.packages.push(spec);
    }

    pub fn ensure_layout(&self) -> ProjectResult<()> {
        for rel in ["mods/stream", "mods/textures", "addon", "scripts", "presets"] {
            let path = self.resolve_rel(rel)?;
            fs::create_dir_all(&path)?;
        }
        Ok(())
    }

    /// Join `rel` onto the workspace. Rejects `..`, absolute paths, and any
    /// symlink or Windows reparse point on the way out of the workspace.
    pub fn resolve_rel(&self, rel: &str) -> ProjectResult<PathBuf> {
        validate_relative(rel)?;
        let mut cur = self.root.clone();
        for component in Path::new(rel).components() {
            match component {
                Component::Normal(part) => {
                    let text = part.to_string_lossy();
                    if text == ".." || text.contains('\0') {
                        return Err(ProjectError::Message("path traversal rejected".into()));
                    }
                    cur.push(part);
                    if cur.exists() {
                        reject_reparse(&cur)?;
                        let canon = canonical_existing(&cur)?;
                        let root_canon = canonical_existing(&self.root)?;
                        if !canon.starts_with(&root_canon) {
                            return Err(ProjectError::Message(
                                "path escapes the project directory".into(),
                            ));
                        }
                    }
                }
                Component::CurDir => {}
                Component::ParentDir => {
                    return Err(ProjectError::Message("path traversal rejected".into()));
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(ProjectError::Message("absolute paths are rejected".into()));
                }
            }
        }
        Ok(cur)
    }

    pub fn read_bytes(&self, rel: &str) -> ProjectResult<Vec<u8>> {
        let path = self.resolve_rel(rel)?;
        reject_reparse(&path)?;
        Ok(fs::read(path)?)
    }

    pub fn write_bytes(&mut self, rel: &str, bytes: &[u8]) -> ProjectResult<()> {
        let path = self.resolve_rel(rel)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            reject_reparse(parent)?;
        }
        if path.exists() {
            reject_reparse(&path)?;
        }
        let before = if path.is_file() { Some(fs::read(&path)?) } else { None };
        atomic_write(&path, bytes)?;
        let rel_key = rel.replace('\\', "/");
        self.dirty.insert(rel_key.clone());
        self.history.push(StudioEdit::FileWrite {
            path: rel_key,
            before,
            after: bytes.to_vec(),
        });
        Ok(())
    }

    pub fn write_text(&mut self, rel: &str, text: &str) -> ProjectResult<()> {
        self.write_bytes(rel, text.as_bytes())
    }

    /// Restore the previous bytes of the last file write, if that is what undo returns.
    pub fn undo_file(&mut self) -> ProjectResult<bool> {
        let Some(edit) = self.history.undo().cloned() else {
            return Ok(false);
        };
        if let StudioEdit::FileWrite { path, before, .. } = edit {
            let dest = self.resolve_rel(&path)?;
            match before {
                Some(bytes) => atomic_write(&dest, &bytes)?,
                None => {
                    if dest.exists() {
                        fs::remove_file(&dest)?;
                    }
                }
            }
            self.dirty.insert(path);
            Ok(true)
        } else {
            Ok(true)
        }
    }

    pub fn save_manifest(&self) -> ProjectResult<()> {
        let path = self.root.join(PROJECT_FILE);
        let mut value = serde_json::to_value(&self.dto)
            .map_err(|e| ProjectError::Message(e.to_string()))?;
        if let Value::Object(map) = &mut value {
            map.insert(
                "schema".into(),
                Value::String("vise.studio.project.v1".into()),
            );
        }
        let text = serde_json::to_string_pretty(&value)
            .map_err(|e| ProjectError::Message(e.to_string()))?;
        atomic_write(&path, text.as_bytes())?;
        Ok(())
    }

    pub fn mark_clean(&mut self) {
        self.dirty.clear();
    }

    pub fn list_asset_files(&self) -> ProjectResult<Vec<(String, Vec<u8>)>> {
        let mut out = Vec::new();
        for top in ["mods/stream", "mods/textures", "addon", "scripts", "presets"] {
            let base = self.resolve_rel(top)?;
            if base.is_dir() {
                collect_files(&self.root, &base, &mut out)?;
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> ProjectResult<()> {
    reject_reparse(dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        reject_reparse(&path)?;
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| ProjectError::Message("file escaped project root".into()))?;
            let key = rel.to_string_lossy().replace('\\', "/");
            validate_relative(&key)?;
            out.push((key, fs::read(&path)?));
        }
    }
    Ok(())
}

pub fn validate_relative(rel: &str) -> ProjectResult<()> {
    if rel.is_empty() {
        return Err(ProjectError::Message("path is empty".into()));
    }
    if rel.len() > 512 {
        return Err(ProjectError::Message("path is longer than 512 bytes".into()));
    }
    if rel.as_bytes().contains(&0) {
        return Err(ProjectError::Message("path contains a NUL byte".into()));
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(ProjectError::Message("path must be relative".into()));
    }
    let bytes = rel.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphanumeric() && bytes[1] == b':' {
        return Err(ProjectError::Message("path must not contain a drive letter".into()));
    }
    for component in rel.split(['/', '\\']) {
        if component.is_empty() || component == "." || component == ".." {
            return Err(ProjectError::Message("path traversal rejected".into()));
        }
    }
    Ok(())
}

fn canonical_dir(path: &Path) -> ProjectResult<PathBuf> {
    fs::create_dir_all(path)?;
    Ok(fs::canonicalize(path)?)
}

fn canonical_existing(path: &Path) -> ProjectResult<PathBuf> {
    Ok(fs::canonicalize(path)?)
}

fn reject_reparse(path: &Path) -> ProjectResult<()> {
    if is_reparse_point(path) {
        return Err(ProjectError::Message(format!(
            "symlink or reparse point rejected: {}",
            path.display()
        )));
    }
    Ok(())
}

fn is_reparse_point(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        const INVALID: u32 = 0xFFFF_FFFF;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetFileAttributesW(name: *const u16) -> u32;
        }
        let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
        attrs != INVALID && (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        std::fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> ProjectResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.vise-tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("bin")
    ));
    {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&tmp, path).or_else(|err| {
        let _ = fs::remove_file(&tmp);
        Err(err)
    })?;
    Ok(())
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "vise-proj-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn project_roundtrip() {
        let dir = scratch();
        let mut project = StudioProject::create(&dir, "Harbor").unwrap();
        project.write_text("scripts/main.luau", "-- hello\n").unwrap();
        project.write_text("mods/stream/pack/a.ydr", "ydr").unwrap();
        project.add_package(PackageSpecDto {
            name: "Harbor".into(),
            version: "0.1.0".into(),
            assets: vec!["scripts/main.luau".into()],
        });
        project.set_active_runner(Some("runner".into()));
        project.save_manifest().unwrap();
        assert!(project.dirty().contains("scripts/main.luau"));
        let opened = StudioProject::open(&dir).unwrap();
        assert_eq!(opened.name(), "Harbor");
        assert_eq!(opened.dto().active_runner.as_deref(), Some("runner"));
        assert_eq!(opened.read_bytes("scripts/main.luau").unwrap(), b"-- hello\n");
        assert!(opened.root().join("mods/textures").is_dir());
        assert!(opened.root().join("addon").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_path_traversal() {
        let dir = scratch();
        let mut project = StudioProject::create(&dir, "Safe").unwrap();
        assert!(project.write_text("../outside.txt", "no").is_err());
        assert!(project.write_text("scripts/../../outside.txt", "no").is_err());
        assert!(project.write_text("scripts/../../../windows/system.ini", "no").is_err());
        assert!(project.resolve_rel(r"scripts\..\..\outside.txt").is_err());
        assert!(validate_relative("C:/windows/system.ini").is_err());
        let outside = dir.parent().unwrap().join("vise-escape-marker.txt");
        assert!(!outside.exists() || outside.is_file());
        let _ = fs::remove_dir_all(&dir);
        assert!(!dir.join("outside.txt").exists());
    }

    #[test]
    fn rejects_reparse_escape() {
        let dir = scratch();
        let project = StudioProject::create(&dir, "Links").unwrap();
        let outside = scratch();
        fs::create_dir_all(&outside).unwrap();
        let link = dir.join("mods").join("stream").join("escape");
        let created = junction_or_symlink(&link, &outside);
        if created {
            let err = project.resolve_rel("mods/stream/escape/secret.txt");
            assert!(err.is_err(), "reparse escape must be rejected");
        }
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    fn junction_or_symlink(link: &Path, target: &Path) -> bool {
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link.to_string_lossy(),
                    &target.to_string_lossy(),
                ])
                .status();
            status.map(|s| s.success()).unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
    }
}
