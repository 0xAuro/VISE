//! Connected storage is one tree. Never overlay chunks from different versions.
use crate::models::{env_value, EnvMap, RunnerInstall, ViseError, ViseResult};
use crate::{mods, runners, updater};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::{NamedTempFile, TempDir};
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const TITLE: &str = "7952987A";
const TREE: &str = "7952987A/saves";
const MAX_FILES: usize = 20_000;
const SCHEMA: &str = "vise.save_snapshot.v1";

pub(crate) fn check_path(path: &Path) -> ViseResult<()> {
    // Check parents first, including junctions above the configured data directory.
    for part in path
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|p| p.has_root())
    {
        if updater::is_reparse_path(part) {
            return Err(ViseError::runner(format!(
                "Refusing reparse point or inaccessible path: {}",
                part.display()
            )));
        }
    }
    if !path.is_absolute() {
        return Err(ViseError::runner("An absolute path is required."));
    }
    Ok(())
}

pub(crate) fn guard(i: &RunnerInstall) -> ViseResult<()> {
    check_path(&i.runner_dir)?;
    if let Some(name) = updater::find_running_runner_processes(&i.runner_dir)
        .into_iter()
        .find(|n| {
            let n = n.to_ascii_lowercase();
            (n.starts_with("victory") && n.ends_with(".exe"))
                || matches!(
                    n.as_str(),
                    "larp.exe"
                        | "hustler.exe"
                        | "darner.exe"
                        | "darner-native.exe"
                        | "vesper.exe"
                        | "revictory.exe"
                        | "game_scarlett_master.exe"
                )
                || i.runner_exe
                    .as_deref()
                    .and_then(Path::file_name)
                    .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&n))
        })
    {
        return Err(ViseError::runner(format!(
            "Close {name} before managing saves or profiles."
        )));
    }
    Ok(())
}

pub(crate) fn resolve_save_root(
    i: &RunnerInstall,
    env: Option<&EnvMap>,
) -> ViseResult<Option<PathBuf>> {
    let dir = &i.runner_dir;
    check_path(dir)?;
    if let Some(p) = &i.launcher_dir {
        check_path(p)?;
    }
    let local = env_value(env, "LOCALAPPDATA").map(PathBuf::from);
    if let Some(p) = &local {
        check_path(p)?;
    }
    let family = format!(
        "{} {} {} {}",
        i.launcher,
        i.label,
        dir.file_name().unwrap_or_default().to_string_lossy(),
        i.runner_exe
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
    )
    .to_lowercase();
    let mut candidates = Vec::new();
    let configured = runners::configured_data_dir(i, env);
    if let Some(p) = &configured {
        candidates.push(p.clone());
    }
    let mut fresh = None;
    let probe_only = family.contains("kelvaroq") || family.contains("coroq");
    if configured.is_none() || family.contains("larpslop") {
        candidates.push(dir.join("data"));
        if let Some(p) = dir.parent() {
            candidates.push(p.join("data"));
        }
        if let Some(base) = local {
            if family.contains("coroq") {
                let root = base.join("Coroq");
                check_path(&root)?;
                if root.is_dir() {
                    for entry in WalkDir::new(root)
                        .max_depth(6)
                        .follow_links(false)
                        .into_iter()
                        .take(2000)
                    {
                        let entry = entry.map_err(io::Error::from)?;
                        if updater::is_reparse_path(entry.path()) {
                            return Err(ViseError::runner("Reparse point in Coroq data."));
                        }
                        if entry.file_name() == TITLE {
                            candidates.push(entry.path().parent().unwrap().to_owned());
                        }
                    }
                }
            } else if family.contains("kelvaroq") {
                candidates.extend([base.join("Kelvaroq"), base.join("Kelvaroq/data")]);
            } else if family.contains("darner") {
                candidates.push(base.join("darner/data"));
            } else if family.contains("hustler") || family.contains("anachronic") {
                candidates.push(base.join("Hustler/data"));
            } else if family.contains("larp") || family.contains("lmb") {
                if family.contains("larpslop") {
                    candidates.push(base.join("larpslop/data"));
                }
                candidates.push(base.join("larp/data"));
            }
        }
    }
    for p in candidates {
        check_path(&p.join(TREE))?;
        if p.join(TITLE).is_dir() {
            return Ok(Some(p));
        }
        if p.is_dir() && !probe_only && !p.join(TITLE).exists() {
            fresh.get_or_insert(p);
        }
    }
    Ok(fresh)
}

pub(crate) fn slug(name: &str) -> String {
    let raw: String = name
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(40)
        .collect();
    let s = raw.trim_matches('-');
    if s.is_empty() || mods::validate_archive_parts(s).is_err() {
        "untitled".into()
    } else {
        s.into()
    }
}

pub(crate) fn unique_id(root: &Path, base: &str, ext: &str) -> ViseResult<String> {
    check_path(root)?;
    for n in 1..=10000 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let limit = if ext.is_empty() { 57 } else { 40 };
        let id = format!("{}{suffix}", &base[..base.len().min(limit - suffix.len())]);
        let path = root.join(format!("{id}{ext}"));
        check_path(&path)?;
        if !path.try_exists()? {
            return Ok(id);
        }
    }
    Err(ViseError::runner("Too many items with this name."))
}

pub(crate) fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut File) -> ViseResult<()>,
) -> ViseResult<()> {
    check_path(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| ViseError::runner("Invalid destination."))?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[derive(Serialize)]
struct Slot {
    name: String,
    label: String,
    modified: String,
    bytes: u64,
    file_count: usize,
}

#[derive(Default)]
struct Tree {
    root: PathBuf,
    files: BTreeMap<PathBuf, u64>,
    directories: Vec<PathBuf>,
    scids: BTreeSet<String>,
    accounts: BTreeSet<String>,
    slots: BTreeMap<String, Slot>,
}

fn label(name: &str) -> String {
    match name {
        "SettingsProfileSettings" => "Settings".into(),
        "SARC0015" => "Autosave".into(),
        _ => match name
            .strip_prefix("SARC")
            .filter(|n| n.len() == 4)
            .and_then(|s| s.parse::<u8>().ok())
        {
            Some(n @ 0..=14) => format!("Slot {}", n + 1),
            _ => name.into(),
        },
    }
}

fn invalid() -> ViseError {
    ViseError::runner("Expected saves/<SCID>/<XUID>/<container>~<hash>/vN/<chunk>.")
}

impl Tree {
    fn read(root: PathBuf) -> ViseResult<Self> {
        check_path(&root)?;
        let mut tree = Self {
            root,
            ..Default::default()
        };
        if !tree.root.try_exists()? {
            return Ok(tree);
        }
        if !tree.root.is_dir() {
            return Err(invalid());
        }
        for entry in WalkDir::new(&tree.root).min_depth(1).follow_links(false) {
            let entry = entry.map_err(io::Error::from)?;
            let path = entry.path();
            if updater::is_reparse_path(path) {
                return Err(ViseError::runner(format!(
                    "Reparse point in saves: {}",
                    path.display()
                )));
            }
            let rel = path.strip_prefix(&tree.root).map_err(|_| invalid())?;
            let parts: Vec<_> = rel
                .iter()
                .map(|p| p.to_str().ok_or_else(invalid))
                .collect::<ViseResult<_>>()?;
            let depth = parts.len();
            if !(entry.file_type().is_dir() && depth <= 4
                || entry.file_type().is_file() && depth == 5)
            {
                return Err(invalid());
            }
            if depth < 5 {
                tree.directories.push(rel.to_owned());
            }
            if depth == 1 {
                tree.scids.insert(parts[0].into());
            } else if depth == 2 {
                tree.accounts.insert(format!("{}/{}", parts[0], parts[1]));
            }
            if depth < 3 {
                continue;
            }
            let (name, hash) = parts[2].split_once('~').ok_or_else(invalid)?;
            if name.is_empty() || hash.is_empty() {
                return Err(invalid());
            }
            let slot = tree.slots.entry(name.into()).or_insert_with(|| Slot {
                name: name.into(),
                label: label(name),
                modified: String::new(),
                bytes: 0,
                file_count: 0,
            });
            if depth == 4 {
                if parts[3]
                    .strip_prefix('v')
                    .and_then(|s| s.parse::<u64>().ok())
                    .is_none()
                {
                    return Err(invalid());
                }
                let date: DateTime<Utc> = fs::metadata(path)?.modified()?.into();
                slot.modified = slot
                    .modified
                    .clone()
                    .max(date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            } else if depth == 5 {
                if tree.files.len() >= MAX_FILES {
                    return Err(ViseError::runner("Save tree exceeds 20,000 files."));
                }
                let bytes = fs::metadata(path)?.len();
                slot.bytes += bytes;
                slot.file_count += 1;
                tree.files.insert(rel.into(), bytes);
            }
        }
        Ok(tree)
    }

    fn compatible(&self, target: &Tree) -> ViseResult<()> {
        if !target.scids.is_empty() && self.scids != target.scids {
            return Err(ViseError::runner(format!(
                "SCID mismatch. Source {:?}, destination {:?}.",
                self.scids, target.scids
            )));
        }
        if !target.accounts.is_empty() && self.accounts != target.accounts {
            return Err(ViseError::runner(format!(
                "SCID/XUID mismatch. Source {:?}, destination {:?}.",
                self.accounts, target.accounts
            )));
        }
        Ok(())
    }

    fn digest(&self) -> String {
        let mut hash = Sha256::new();
        for (p, size) in &self.files {
            hash.update(p.to_string_lossy().replace('\\', "/"));
            hash.update([0]);
            hash.update(size.to_le_bytes());
        }
        hex::encode(hash.finalize())
    }

    fn copy_into(&self, dst: &Path) -> ViseResult<()> {
        fs::create_dir_all(dst)?;
        for dir in &self.directories {
            fs::create_dir_all(dst.join(dir))?;
        }
        for (rel, size) in &self.files {
            let src = self.root.join(rel);
            check_path(&src)?;
            let out = dst.join(rel);
            if fs::copy(src, out)? != *size {
                return Err(ViseError::runner("Save changed during copy."));
            }
        }
        Ok(())
    }
}

pub(crate) struct Saves<'a> {
    pub install: &'a RunnerInstall,
    pub base: PathBuf,
    pub env: Option<&'a EnvMap>,
}

impl Saves<'_> {
    pub fn directory(&self, kind: &str) -> ViseResult<PathBuf> {
        if mods::validate_archive_parts(&self.install.id)?.len() != 1
            || self.install.id.contains('/')
        {
            return Err(invalid());
        }
        let dir = self.base.join(kind).join(&self.install.id);
        check_path(&dir)?;
        Ok(dir)
    }
    fn snapshots(&self) -> ViseResult<PathBuf> {
        self.directory("save-snapshots")
    }

    fn live(&self) -> ViseResult<Tree> {
        guard(self.install)?;
        let root = resolve_save_root(self.install, self.env)?
            .ok_or_else(|| ViseError::runner("No save folder for this runner."))?;
        Tree::read(root.join(TREE))
    }

    fn snapshot_path(&self, id: &str) -> ViseResult<PathBuf> {
        if id.len() < 18
            || id.len() > 57
            || !id.is_ascii()
            || !id[17..]
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || !id[..17].bytes().enumerate().all(|(n, c)| match n {
                8 => c == b'T',
                15 => c == b'Z',
                16 => c == b'-',
                _ => c.is_ascii_digit(),
            })
        {
            return Err(ViseError::runner("Invalid snapshot id."));
        }
        let dir = self.snapshots()?.join(id);
        check_path(&dir.join("manifest.json"))?;
        Ok(dir)
    }

    fn manifest(&self, id: &str) -> ViseResult<Value> {
        let value: Value =
            serde_json::from_slice(&fs::read(self.snapshot_path(id)?.join("manifest.json"))?)?;
        if value["schema"] != SCHEMA || value["id"] != id || value["install_id"] != self.install.id
        {
            return Err(ViseError::runner("Invalid snapshot manifest."));
        }
        Ok(value)
    }

    fn snapshot(&self, id: &str) -> ViseResult<Tree> {
        let m = self.manifest(id)?;
        let path = self.snapshot_path(id)?.join(TREE);
        let tree = Tree::read(path)?;
        if m["sha256"] != tree.digest() || !tree.root.is_dir() {
            return Err(ViseError::runner("Incomplete or modified save snapshot."));
        }
        Ok(tree)
    }

    pub fn list_slots(&self) -> ViseResult<Value> {
        guard(self.install)?;
        let root = resolve_save_root(self.install, self.env)?;
        let mut slots = Vec::new();
        let mut open = root.clone();
        if let Some(dir) = &root {
            let tree = Tree::read(dir.join(TREE))?;
            if tree.root.is_dir() {
                open = Some(tree.root);
            }
            slots = tree.slots.into_values().collect();
        }
        let mut snapshots = vec![];
        let dir = self.snapshots()?;
        if dir.try_exists()? {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let id = entry.file_name().to_string_lossy().into_owned();
                if !id.starts_with('.') && entry.file_type()?.is_dir() {
                    snapshots.push(self.manifest(&id)?);
                }
            }
        }
        snapshots.sort_by(|a, b| b["created_at"].as_str().cmp(&a["created_at"].as_str()));
        Ok(json!({"root":root,"open_path":open,"slots":slots,"snapshots":snapshots}))
    }

    fn save_tree(&self, tree: &Tree, name: &str) -> ViseResult<String> {
        let now = Utc::now();
        let stamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let name = if name.trim().is_empty() {
            &stamp
        } else {
            name.trim()
        };
        let dir = self.snapshots()?;
        let id = unique_id(&dir, &format!("{stamp}-{}", slug(name)), "")?;
        fs::create_dir_all(&dir)?;
        let tmp = tempfile::tempdir_in(&dir)?;
        tree.copy_into(&tmp.path().join(TREE))?;
        let manifest = json!({"schema":SCHEMA,"id":id,"name":name,"created_at":now.to_rfc3339(),"install_id":self.install.id,
            "launcher":self.install.label,"source_path":tree.root,"file_count":tree.files.len(),"bytes":tree.files.values().sum::<u64>(),"sha256":tree.digest()});
        fs::write(
            tmp.path().join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        fs::rename(tmp.path(), dir.join(&id))?;
        Ok(id)
    }

    pub fn backup(&self, name: &str) -> ViseResult<String> {
        let tree = self.live()?;
        if tree.files.is_empty() {
            return Err(ViseError::runner("There are no saves to back up yet."));
        }
        self.save_tree(&tree, name)
    }

    pub fn delete(&self, id: &str) -> ViseResult<()> {
        guard(self.install)?;
        self.snapshot(id)?;
        let path = self.snapshot_path(id)?;
        for entry in WalkDir::new(&path) {
            if updater::is_reparse_path(entry.map_err(io::Error::from)?.path()) {
                return Err(invalid());
            }
        }
        fs::remove_dir_all(path)?;
        Ok(())
    }

    fn replace(&self, src: &Tree, action: &str) -> ViseResult<String> {
        let dst = self.live()?;
        if src.files.is_empty() {
            return Err(ViseError::runner("No save files to transfer."));
        }
        src.compatible(&dst)?;
        if runners::same_path(&src.root, &dst.root) {
            return Err(ViseError::runner(
                "These runners share the same save folder.",
            ));
        }
        let id = self.save_tree(
            &dst,
            &format!("pre-{action}-{}", Utc::now().format("%Y%m%dT%H%M%SZ")),
        )?;
        let swap = || -> ViseResult<()> {
            let parent = dst.root.parent().unwrap();
            fs::create_dir_all(parent)?;
            let stage = tempfile::tempdir_in(parent)?;
            let new = stage.path().join("new");
            let old = stage.path().join("old");
            src.copy_into(&new)?;
            guard(self.install)?;
            check_path(&dst.root)?;
            let existed = dst.root.try_exists()?;
            if existed {
                fs::rename(&dst.root, &old)?;
            }
            if let Err(err) = fs::rename(new, &dst.root) {
                if existed && fs::rename(&old, &dst.root).is_err() {
                    return Err(ViseError::runner(format!(
                        "{err}. Original retained at {}",
                        stage.keep().display()
                    )));
                }
                return Err(err.into());
            }
            Ok(())
        };
        swap().map_err(|err| ViseError::runner(format!("{err} Safety snapshot: {id}")))?;
        Ok(id)
    }

    pub fn check_restore(&self, id: &str) -> ViseResult<()> {
        let src = self.snapshot(id)?;
        if src.files.is_empty() {
            return Err(invalid());
        }
        src.compatible(&self.live()?)
    }

    pub fn restore(&self, id: &str) -> ViseResult<String> {
        self.replace(&self.snapshot(id)?, "restore")
    }

    pub fn copy_to(&self, dst: &Saves) -> ViseResult<String> {
        dst.replace(&self.live()?, "copy")
    }

    pub fn export_zip(&self, id: &str, dest: &Path, profile: Option<&[u8]>) -> ViseResult<()> {
        guard(self.install)?;
        let tree = if id == "live" || id.is_empty() {
            self.live()?
        } else {
            self.snapshot(id)?
        };
        if tree.files.is_empty() {
            return Err(ViseError::runner("There are no saves to export."));
        }
        atomic_write(dest, |file| {
            let mut zip = ZipWriter::new(file);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let prefix = if let Some(bytes) = profile {
                zip.start_file("profile.json", options)
                    .map_err(io::Error::from)?;
                zip.write_all(bytes)?;
                TREE
            } else {
                "saves"
            };
            for rel in tree.files.keys() {
                let path = tree.root.join(rel);
                check_path(&path)?;
                zip.start_file(
                    format!("{prefix}/{}", rel.to_string_lossy().replace('\\', "/")),
                    options,
                )
                .map_err(io::Error::from)?;
                io::copy(&mut File::open(path)?, &mut zip)?;
            }
            zip.finish().map_err(io::Error::from)?;
            Ok(())
        })
    }

    pub fn import_zip(&self, path: &Path) -> ViseResult<String> {
        guard(self.install)?;
        let (_tmp, tree, _) = unpack(path, false)?;
        self.replace(&tree, "restore")
    }

    pub fn import_linked(
        &self,
        path: &Path,
        validate: impl FnOnce(&[u8]) -> ViseResult<String>,
    ) -> ViseResult<String> {
        let (_tmp, tree, bytes) = unpack(path, true)?;
        let name = validate(&bytes)?;
        self.save_tree(&tree, &name)
    }
}

// Normalize only the two accepted prefixes. A profile archive is staged and
// linked to a new local snapshot, never restored merely by importing it.
fn unpack(path: &Path, profile: bool) -> ViseResult<(TempDir, Tree, Vec<u8>)> {
    check_path(path)?;
    let mut zip = ZipArchive::new(File::open(path)?).map_err(io::Error::from)?;
    if zip.len() > mods::MAX_MOD_ARCHIVE_ENTRIES {
        return Err(invalid());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("saves");
    let mut total = 0u64;
    let mut json = Vec::new();
    for n in 0..zip.len() {
        let file = zip.by_index(n).map_err(io::Error::from)?;
        let len = file.size();
        total = total.checked_add(len).ok_or_else(invalid)?;
        if total > mods::MAX_MOD_ARCHIVE_BYTES
            || mods::exceeds_compression_ratio(len, file.compressed_size())
            || file.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
        {
            return Err(invalid());
        }
        let name = file.name();
        // The validator rejects '~' for mods. Saves require it between name and hash.
        mods::validate_archive_parts(&name.replace('~', "_"))?;
        if file.is_dir() {
            continue;
        }
        if profile && name == "profile.json" && json.is_empty() && len <= crate::library::MAX_JSON {
            file.take(len + 1).read_to_end(&mut json)?;
            if json.len() as u64 != len {
                return Err(invalid());
            }
            continue;
        }
        let rel = name
            .strip_prefix("7952987A/saves/")
            .or_else(|| name.strip_prefix("saves/"))
            .ok_or_else(invalid)?;
        let parts: Vec<_> = rel.split('/').collect();
        if parts.len() != 5 || parts.iter().any(|s| s.is_empty() || *s == ".") {
            return Err(invalid());
        }
        if !matches!(parts[4], "manifest" | "blobs")
            && !parts[4].bytes().all(|b| b.is_ascii_digit())
        {
            return Err(invalid());
        }
        let out = root.join(rel);
        fs::create_dir_all(out.parent().unwrap())?;
        if io::copy(&mut file.take(len + 1), &mut File::create_new(out)?)? != len {
            return Err(invalid());
        }
    }
    let tree = Tree::read(root)?;
    if tree.files.is_empty() || profile && json.is_empty() {
        return Err(invalid());
    }
    Ok((tmp, tree, json))
}
