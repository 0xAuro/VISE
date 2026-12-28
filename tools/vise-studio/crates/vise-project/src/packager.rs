//! One-click VISE mod packager.
//!
//! Writes `vise.mod.json` (`schema` = `vise.mod.v1`, the contract in
//! `core/include/vise/mod_package.hpp`) plus a stored ZIP whose first path
//! component is the package id. Executable extensions are refused unless the
//! caller sets `allow_executables`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::api::PackageResultDto;
use crate::project::{validate_relative, StudioProject};

pub const GAME_BUILD: &str = "1.0.2.1";
pub const MOD_SCHEMA: &str = "vise.mod.v1";

const BLOCKED_EXT: &[&str] = &["exe", "bat", "ps1", "cmd", "com", "scr"];

#[derive(Debug, Clone)]
pub struct PackageRequest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub allow_executables: bool,
    pub output: PathBuf,
    /// Project-relative paths and file bytes included in the archive.
    pub files: Vec<(String, Vec<u8>)>,
}

/// Shared API record plus the hash and entry count the DTO does not carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageBuild {
    pub dto: PackageResultDto,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub entry_count: u32,
}

pub fn package_project(
    project: &StudioProject,
    output: impl AsRef<Path>,
    id: &str,
    version: &str,
    author: &str,
    allow_executables: bool,
) -> PackageBuild {
    let files = match project.list_asset_files() {
        Ok(files) => files,
        Err(err) => return failed(output.as_ref(), err.to_string()),
    };
    package(PackageRequest {
        id: id.to_string(),
        name: project.name().to_string(),
        version: version.to_string(),
        author: author.to_string(),
        allow_executables,
        output: output.as_ref().to_path_buf(),
        files,
    })
}

pub fn package(req: PackageRequest) -> PackageBuild {
    if let Err(err) = valid_package_id(&req.id) {
        return failed(&req.output, err);
    }
    if req.version.is_empty() || req.version.len() > 64 {
        return failed(&req.output, "version is empty or too long");
    }
    if req.name.is_empty() || req.name.len() > 128 {
        return failed(&req.output, "name is empty or too long");
    }
    let mut staged: Vec<(String, Vec<u8>)> = Vec::new();
    for (rel, bytes) in &req.files {
        let rel = rel.replace('\\', "/");
        if let Err(err) = validate_relative(&rel) {
            return failed(&req.output, err.to_string());
        }
        let archive_rel = match archive_path(&rel) {
            Ok(p) => p,
            Err(err) => return failed(&req.output, err),
        };
        if !req.allow_executables && is_blocked(&archive_rel) {
            return failed(
                &req.output,
                format!("refusing executable entry '{archive_rel}' (set allow_executables to override)"),
            );
        }
        staged.push((archive_rel, bytes.clone()));
    }
    staged.sort_by(|a, b| a.0.cmp(&b.0));
    staged.dedup_by(|a, b| a.0 == b.0);

    let manifest = match build_manifest(&req, &staged) {
        Ok(text) => text,
        Err(err) => return failed(&req.output, err),
    };
    let manifest_name = format!("{}/vise.mod.json", req.id);
    let mut entries = vec![(manifest_name, manifest.into_bytes())];
    for (rel, bytes) in staged {
        entries.push((format!("{}/{}", req.id, rel), bytes));
    }
    if entries.len() > 4096 {
        return failed(&req.output, "package has too many entries");
    }
    let zip = write_stored_zip(&entries);
    let sha = sha256_hex(&zip);
    if let Some(parent) = req.output.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(err) = fs::create_dir_all(parent) {
                return failed(&req.output, err.to_string());
            }
        }
    }
    if let Err(err) = write_atomic_pub(&req.output, &zip) {
        return failed(&req.output, err);
    }
    let path = req.output.to_string_lossy().replace('\\', "/");
    let entry_count = entries.len() as u32;
    let bytes = zip.len() as u64;
    PackageBuild {
        dto: PackageResultDto {
            ok: true,
            output_path: path.clone(),
            bytes,
            errors: Vec::new(),
        },
        path,
        bytes,
        sha256: sha,
        entry_count,
    }
}

fn write_atomic_pub(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::project::atomic_write(path, bytes).map_err(|e| e.to_string())
}

fn failed(output: &Path, err: impl Into<String>) -> PackageBuild {
    let path = output.to_string_lossy().replace('\\', "/");
    let message = err.into();
    PackageBuild {
        dto: PackageResultDto {
            ok: false,
            output_path: path.clone(),
            bytes: 0,
            errors: vec![message],
        },
        path,
        bytes: 0,
        sha256: String::new(),
        entry_count: 0,
    }
}

/// Map a workspace path onto the package-relative asset path VISE scans.
pub fn archive_path(rel: &str) -> Result<String, String> {
    let rel = rel.trim_matches('/');
    let mapped = if let Some(rest) = rel.strip_prefix("mods/stream/") {
        format!("stream/{rest}")
    } else if let Some(rest) = rel.strip_prefix("mods/textures/") {
        format!("textures/{rest}")
    } else if let Some(rest) = rel.strip_prefix("scripts/") {
        format!("scripts/{rest}")
    } else if let Some(rest) = rel.strip_prefix("presets/") {
        format!("presets/{rest}")
    } else if let Some(rest) = rel.strip_prefix("addon/") {
        format!("addon/{rest}")
    } else if rel.starts_with("stream/")
        || rel.starts_with("textures/")
        || rel.starts_with("scripts/")
        || rel.starts_with("presets/")
        || rel.starts_with("addon/")
    {
        rel.to_string()
    } else {
        return Err(format!("asset '{rel}' is outside stream/textures/scripts/presets/addon"));
    };
    validate_relative(&mapped).map_err(|e| e.to_string())?;
    Ok(mapped)
}

pub fn build_manifest(req: &PackageRequest, staged: &[(String, Vec<u8>)]) -> Result<String, String> {
    let mut stream = Vec::new();
    let mut textures = Vec::new();
    let mut scripts = Vec::new();
    let mut presets = Vec::new();
    let mut addon = Vec::new();
    for (rel, _) in staged {
        if rel.starts_with("stream/") {
            stream.push(rel.clone());
        } else if rel.starts_with("textures/") {
            textures.push(rel.clone());
        } else if rel.starts_with("scripts/") {
            scripts.push(rel.clone());
        } else if rel.starts_with("presets/") {
            presets.push(rel.clone());
        } else if rel.starts_with("addon/") {
            addon.push(rel.clone());
        }
    }
    let entry = scripts.iter().find(|p| p.to_ascii_lowercase().ends_with(".luau")).cloned();
    if let Some(entry) = &entry {
        if !valid_entry_path(entry) {
            return Err(format!("entry '{entry}' is invalid"));
        }
    }
    let mut value = json!({
        "schema": MOD_SCHEMA,
        "id": req.id,
        "name": req.name,
        "version": req.version,
        "author": req.author,
        "game_build": GAME_BUILD,
        "stream": stream,
        "textures": textures,
        "scripts": scripts,
        "presets": presets,
        "addon": addon,
        "load_order": 0,
    });
    if let Some(entry) = entry {
        value["entry"] = Value::String(entry);
    }
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

pub fn valid_package_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("id is empty".into());
    }
    if id.len() > 64 {
        return Err("id is longer than 64 bytes".into());
    }
    let mut chars = id.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_alphanumeric() {
        return Err("id must start with an ASCII letter or digit".into());
    }
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-') {
        return Err("id may only contain ASCII letters, digits, '.', '_' and '-'".into());
    }
    let lower = id.to_ascii_lowercase();
    if matches!(lower.as_str(), "lib" | "examples" | ".data" | ".disabled") {
        return Err("id is reserved".into());
    }
    if id.ends_with('.') || id.contains("..") {
        return Err("id must not contain '..' or end with '.'".into());
    }
    let stem = lower.split('.').next().unwrap_or("");
    if matches!(stem, "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
    {
        return Err("id is a Windows reserved device name".into());
    }
    Ok(())
}

fn valid_entry_path(rel: &str) -> bool {
    validate_relative(rel).is_ok() && rel.to_ascii_lowercase().ends_with(".luau") && rel.len() > ".luau".len()
}

fn is_blocked(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    BLOCKED_EXT.iter().any(|b| *b == ext)
}

/// Stored-only ZIP (method 0) with CRC-32 and a trailing EOCD. No extra crates.
pub fn write_stored_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut locals = Vec::new();
    let mut central = Vec::new();
    let mut offset: u32 = 0;
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let mut local = Vec::new();
        local.extend_from_slice(&0x04034b50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes()); // version needed
        local.extend_from_slice(&0x0800u16.to_le_bytes()); // utf-8
        local.extend_from_slice(&0u16.to_le_bytes()); // method stored
        local.extend_from_slice(&0u16.to_le_bytes()); // time
        local.extend_from_slice(&0u16.to_le_bytes()); // date
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name_bytes);
        local.extend_from_slice(data);
        locals.extend_from_slice(&local);

        let mut cen = Vec::new();
        cen.extend_from_slice(&0x02014b50u32.to_le_bytes());
        cen.extend_from_slice(&20u16.to_le_bytes());
        cen.extend_from_slice(&20u16.to_le_bytes());
        cen.extend_from_slice(&0x0800u16.to_le_bytes());
        cen.extend_from_slice(&0u16.to_le_bytes());
        cen.extend_from_slice(&0u16.to_le_bytes());
        cen.extend_from_slice(&0u16.to_le_bytes());
        cen.extend_from_slice(&crc.to_le_bytes());
        cen.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cen.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cen.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cen.extend_from_slice(&0u16.to_le_bytes()); // extra
        cen.extend_from_slice(&0u16.to_le_bytes()); // comment
        cen.extend_from_slice(&0u16.to_le_bytes()); // disk
        cen.extend_from_slice(&0u16.to_le_bytes()); // int attr
        cen.extend_from_slice(&0u32.to_le_bytes()); // ext attr
        cen.extend_from_slice(&offset.to_le_bytes());
        cen.extend_from_slice(name_bytes);
        central.extend_from_slice(&cen);
        offset = offset.saturating_add(local.len() as u32);
    }
    let mut out = locals;
    let central_start = out.len() as u32;
    out.extend_from_slice(&central);
    let central_size = (out.len() as u32).saturating_sub(central_start);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = sha256(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::StudioProject;
    use crate::tuning::{TimeCyclePreset, WeaponTuningPreset};

    #[test]
    fn sha_and_crc_known_vectors() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn zip_eocd_and_manifest() {
        let dir = std::env::temp_dir().join(format!("vise-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut project = StudioProject::create(&dir, "Trailer").unwrap();
        let mut tc = TimeCyclePreset::new("noon").unwrap();
        tc.set_var("fog_density", 0.2).unwrap();
        project
            .write_text("presets/noon.timecycle.json", &tc.to_json_string().unwrap())
            .unwrap();
        let mut weapon = WeaponTuningPreset::new("pistol", "WEAPON_PISTOL").unwrap();
        weapon.set_field("damage", 32.0).unwrap();
        project
            .write_text("presets/pistol.weapon.json", &weapon.to_json_string().unwrap())
            .unwrap();
        project.write_text("scripts/main.luau", "return {}\n").unwrap();
        project.write_text("mods/stream/city/a.ydr", "mesh").unwrap();
        project.write_text("mods/textures/city.ytd", "tex").unwrap();
        let out = dir.join("packages").join("trailer.zip");
        let built = package_project(&project, &out, "trailer", "0.4.4", "leti", false);
        assert!(built.dto.ok, "{:?}", built.dto.errors);
        assert_eq!(built.bytes, fs::metadata(&out).unwrap().len());
        assert_eq!(built.sha256, sha256_hex(&fs::read(&out).unwrap()));
        assert!(built.entry_count >= 5);
        let bytes = fs::read(&out).unwrap();
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        let eocd = bytes.windows(4).rposition(|w| w == b"PK\x05\x06").unwrap();
        let count = u16::from_le_bytes([bytes[eocd + 8], bytes[eocd + 9]]);
        assert_eq!(count as u32, built.entry_count);
        let central = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        assert_eq!(&bytes[central..central + 4], b"PK\x01\x02");
        // CRC of the first local file matches the header.
        let name_len = u16::from_le_bytes([bytes[26], bytes[27]]) as usize;
        let comp = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
        let crc_hdr = u32::from_le_bytes(bytes[14..18].try_into().unwrap());
        let data = &bytes[30 + name_len..30 + name_len + comp];
        assert_eq!(crc32(data), crc_hdr);
        assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 0); // stored
        let manifest = std::str::from_utf8(data).unwrap();
        let parsed: Value = serde_json::from_str(manifest).unwrap();
        assert_eq!(parsed["schema"], "vise.mod.v1");
        assert_eq!(parsed["id"], "trailer");
        assert_eq!(parsed["game_build"], "1.0.2.1");
        assert_eq!(parsed["author"], "leti");
        assert_eq!(parsed["entry"], "scripts/main.luau");
        assert!(parsed["stream"].as_array().unwrap().iter().any(|v| v == "stream/city/a.ydr"));
        assert!(parsed["textures"].as_array().unwrap().iter().any(|v| v == "textures/city.ytd"));
        assert!(parsed["presets"].as_array().unwrap().iter().any(|v| v == "presets/noon.timecycle.json"));
        let tc_json = TimeCyclePreset::parse(&project.read_bytes("presets/noon.timecycle.json").unwrap().iter().map(|b| *b as char).collect::<String>()).unwrap();
        assert_eq!(tc_json.id, "noon");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_executables() {
        let req = PackageRequest {
            id: "ok_mod".into(),
            name: "Ok".into(),
            version: "1.0.0".into(),
            author: "a".into(),
            allow_executables: false,
            output: std::env::temp_dir().join("should-not.zip"),
            files: vec![("scripts/run.bat".into(), b"@echo off".to_vec())],
        };
        let built = package(req);
        assert!(!built.dto.ok);
        assert!(built.dto.errors[0].contains("refusing executable"));
        let allowed = package(PackageRequest {
            id: "ok_mod".into(),
            name: "Ok".into(),
            version: "1.0.0".into(),
            author: "a".into(),
            allow_executables: true,
            output: std::env::temp_dir().join(format!("vise-allow-{}.zip", std::process::id())),
            files: vec![("scripts/run.bat".into(), b"@echo off".to_vec())],
        });
        assert!(allowed.dto.ok, "{:?}", allowed.dto.errors);
        let _ = fs::remove_file(allowed.path.replace('/', "\\"));
        let _ = fs::remove_file(&allowed.path);
    }
}
