//! TimeCycle and weapon-ballistics preset builders.
//!
//! Exported `*.timecycle.json` follows `parse_timecycle_preset_json` in
//! `core/src/timecycle.cpp` (`schema` = `vise.timecycle.v1`). Weapon presets
//! use the field names, aliases, and numeric ranges from
//! `core/src/weapon_tuning.cpp`.

use serde_json::{json, Map, Value};

pub const TC_SCHEMA: &str = "vise.timecycle.v1";
pub const WEAPON_SCHEMA: &str = "vise.weapon.tuning.v1";
pub const TC_ID_MAX: usize = 64;
pub const TC_MAX_MODIFIERS: usize = 32;
pub const TC_MAX_VARS: usize = 256;
pub const TC_MAX_STRENGTH: f32 = 10.0;
pub const TC_MAX_FADE: f32 = 3600.0;

/// Curated `TcVarInfo` row: friendly alias, RAGE name, JOAAT, frame index, default, blend type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TcVarInfo {
    pub alias: &'static str,
    pub rage_name: &'static str,
    pub hash: u32,
    pub index: u32,
    pub default_value: f32,
    pub blend_type: u32,
}

pub const KNOWN_TC_VARS: &[TcVarInfo] = &[
    TcVarInfo { alias: "sun_col_r", rage_name: "light_dir_col_r", hash: 0xEB32E536, index: 0, default_value: 0.890, blend_type: 3 },
    TcVarInfo { alias: "sun_col_g", rage_name: "light_dir_col_g", hash: 0x53D5B682, index: 1, default_value: 0.675, blend_type: 3 },
    TcVarInfo { alias: "sun_col_b", rage_name: "light_dir_col_b", hash: 0x0E172B06, index: 2, default_value: 0.392, blend_type: 3 },
    TcVarInfo { alias: "light_dir_mult", rage_name: "light_dir_mult", hash: 0x87B26548, index: 3, default_value: 14.750, blend_type: 3 },
    TcVarInfo { alias: "sun_intensity", rage_name: "light_dir_sun_mult", hash: 0x83C772E2, index: 4, default_value: 1.0, blend_type: 3 },
    TcVarInfo { alias: "moon_intensity", rage_name: "light_dir_moon_mult", hash: 0x08193ED8, index: 5, default_value: 1.0, blend_type: 3 },
    TcVarInfo { alias: "ambient_sky", rage_name: "ambient_sky_intensity", hash: 0x33C35214, index: 204, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sun_illuminance", rage_name: "sky_scattering_sun_illuminance", hash: 0xA9C33D4F, index: 427, default_value: 100000.0, blend_type: 2 },
    TcVarInfo { alias: "sun_scatter_mult", rage_name: "sky_scattering_sun_intensity_multiplier", hash: 0xF00B26BB, index: 428, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "moon_illuminance", rage_name: "sky_scattering_moon_illuminance", hash: 0xEE616637, index: 429, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sun_scatter_r", rage_name: "sky_scattering_sun_col_r", hash: 0x7ABB393D, index: 433, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sun_scatter_g", rage_name: "sky_scattering_sun_col_g", hash: 0x0E1BE000, index: 434, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sun_scatter_b", rage_name: "sky_scattering_sun_col_b", hash: 0xA9439651, index: 435, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sky_scatter_r", rage_name: "sky_scattering_sky_col_r", hash: 0xE5187337, index: 436, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sky_scatter_g", rage_name: "sky_scattering_sky_col_g", hash: 0xA6977632, index: 437, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sky_scatter_b", rage_name: "sky_scattering_sky_col_b", hash: 0xCA05BD0E, index: 438, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sun_disc_size", rage_name: "sky_sun_disc_size", hash: 0xCC8171FC, index: 459, default_value: 2.5, blend_type: 2 },
    TcVarInfo { alias: "fog_density", rage_name: "local_atmosphere_fog_density", hash: 0x1FB58908, index: 486, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "fog_height", rage_name: "local_atmosphere_fog_height", hash: 0x6BBDA9C6, index: 487, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "fog_falloff", rage_name: "local_atmosphere_fog_falloff", hash: 0x367C09A2, index: 488, default_value: 50.0, blend_type: 2 },
    TcVarInfo { alias: "fog_density_layer_1", rage_name: "local_atmosphere_fog_density_layer_1", hash: 0x55CD3591, index: 489, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "fog_volume_mult", rage_name: "local_atmosphere_fog_volume_global_density_mult", hash: 0xCBDCD988, index: 499, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "sky_col_r", rage_name: "local_atmosphere_sky_col_r", hash: 0x8C2A20CC, index: 579, default_value: 1.0, blend_type: 3 },
    TcVarInfo { alias: "sky_col_g", rage_name: "local_atmosphere_sky_col_g", hash: 0x9BE44044, index: 580, default_value: 1.0, blend_type: 3 },
    TcVarInfo { alias: "sky_col_b", rage_name: "local_atmosphere_sky_col_b", hash: 0xE4475109, index: 581, default_value: 1.0, blend_type: 3 },
    TcVarInfo { alias: "sky_intensity", rage_name: "local_atmosphere_sky_intensity", hash: 0x101842DD, index: 582, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "haze", rage_name: "local_atmosphere_haze_intensity", hash: 0x49344759, index: 609, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "fog_shadow", rage_name: "local_atmosphere_fog_shadow_intensity", hash: 0xCB6558B5, index: 612, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "light_pollution", rage_name: "local_atmosphere_light_pollution_intensity", hash: 0x810C9AF5, index: 616, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "light_pollution_r", rage_name: "local_atmosphere_light_pollution_color_r", hash: 0x243C8A0C, index: 617, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "light_pollution_g", rage_name: "local_atmosphere_light_pollution_color_g", hash: 0xF81431D8, index: 618, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "light_pollution_b", rage_name: "local_atmosphere_light_pollution_color_b", hash: 0xB57BAC98, index: 619, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "bloom", rage_name: "postfx_intensity_bloom", hash: 0x5023E4B8, index: 648, default_value: 2.880, blend_type: 2 },
    TcVarInfo { alias: "desaturation", rage_name: "postfx_desaturation", hash: 0x66C4FCF2, index: 654, default_value: 0.700, blend_type: 2 },
    TcVarInfo { alias: "film_grain", rage_name: "postfx_noise", hash: 0xAA4D2860, index: 655, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "vignette", rage_name: "postfx_vignette_intensity", hash: 0xC51C8494, index: 741, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "exposure", rage_name: "postfx_exposure", hash: 0xE23A8279, index: 794, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "exposure_tweak", rage_name: "postfx_exposure_tweak", hash: 0x34A0C760, index: 795, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "chromatic_aberration", rage_name: "chrom_aberration_coeff", hash: 0xB0709481, index: 822, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "contrast", rage_name: "postfx_contrast_amount", hash: 0xAD957EFF, index: 876, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "wind_speed_mult", rage_name: "wind_speed_mult", hash: 0x8DA65FA3, index: 1105, default_value: 1.0, blend_type: 2 },
    TcVarInfo { alias: "color_temp", rage_name: "color_temperature_target", hash: 0x9130F059, index: 1137, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "color_tint", rage_name: "color_temperature_tint", hash: 0x9C27E2F7, index: 1139, default_value: 0.0, blend_type: 2 },
    TcVarInfo { alias: "wetness_max", rage_name: "maximum_wetness", hash: 0x6BE7BF59, index: 1168, default_value: 1.0, blend_type: 5 },
];

/// ASCII case-folded JOAAT32 (`timecycle_joaat` in `timecycle.hpp`).
pub fn timecycle_joaat(text: &str) -> u32 {
    let mut h: u32 = 0;
    for ch in text.bytes() {
        let c = if ch.is_ascii_uppercase() { ch + 32 } else { ch };
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

pub fn find_tc_var(name_or_alias: &str) -> Option<&'static TcVarInfo> {
    let needle = name_or_alias;
    KNOWN_TC_VARS.iter().find(|v| eq_ignore_ascii(v.alias, needle) || eq_ignore_ascii(v.rage_name, needle))
}

pub fn search_tc_vars(query: &str) -> Vec<&'static TcVarInfo> {
    let q = query.trim();
    if q.is_empty() {
        return KNOWN_TC_VARS.iter().collect();
    }
    KNOWN_TC_VARS
        .iter()
        .filter(|v| {
            contains_ignore_ascii(v.alias, q)
                || contains_ignore_ascii(v.rage_name, q)
                || format!("{:08x}", v.hash).contains(&q.to_ascii_lowercase())
        })
        .collect()
}

pub fn resolve_timecycle_var_hash(name_or_alias: &str) -> u32 {
    if name_or_alias.is_empty() {
        return 0;
    }
    if let Some(hex) = parse_hex_u32(name_or_alias) {
        return hex;
    }
    if let Some(known) = find_tc_var(name_or_alias) {
        return known.hash;
    }
    timecycle_joaat(name_or_alias)
}

fn parse_hex_u32(text: &str) -> Option<u32> {
    let rest = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))?;
    if rest.is_empty() || rest.len() > 8 || !rest.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(rest, 16).ok()
}

fn eq_ignore_ascii(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn contains_ignore_ascii(hay: &str, needle: &str) -> bool {
    hay.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
}

fn valid_layer_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < TC_ID_MAX
        && id.bytes().all(|c| {
            c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b':' || c == b'.'
        })
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimeCycleModifier {
    pub name: String,
    pub hash: u32,
    pub strength: f32,
    pub priority: i32,
    pub layer_order: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimeCycleVarEdit {
    pub name: String,
    pub hash: u32,
    pub value: f32,
    pub alpha: f32,
    pub blend: &'static str,
    pub priority: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimeCyclePreset {
    pub id: String,
    pub name: String,
    pub priority: i32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub enabled: bool,
    pub modifiers: Vec<TimeCycleModifier>,
    pub vars: Vec<TimeCycleVarEdit>,
}

impl TimeCyclePreset {
    pub fn new(id: impl Into<String>) -> Result<Self, String> {
        let id = id.into();
        if !valid_layer_id(&id) {
            return Err("invalid id (expected 1..63 ASCII [A-Za-z0-9._:-])".into());
        }
        Ok(Self {
            name: id.clone(),
            id,
            priority: 0,
            fade_in: 0.0,
            fade_out: 0.0,
            enabled: true,
            modifiers: Vec::new(),
            vars: Vec::new(),
        })
    }

    pub fn set_modifier(&mut self, name: &str, strength: f32) -> Result<(), String> {
        if name.is_empty() || name.len() > 128 {
            return Err("modifier name must be a non-empty string".into());
        }
        if !strength.is_finite() || !(0.0..=TC_MAX_STRENGTH).contains(&strength) {
            return Err("modifier strength must be in [0, 10]".into());
        }
        if self.modifiers.len() >= TC_MAX_MODIFIERS && self.modifiers.iter().all(|m| m.name != name) {
            return Err("modifiers exceeds max limit (32)".into());
        }
        let hash = if let Some(h) = parse_hex_u32(name) { h } else { timecycle_joaat(name) };
        if hash == 0 {
            return Err("modifier hash resolved to 0".into());
        }
        if let Some(existing) = self.modifiers.iter_mut().find(|m| m.name == name) {
            existing.strength = strength;
            existing.hash = hash;
        } else {
            self.modifiers.push(TimeCycleModifier {
                name: name.to_string(),
                hash,
                strength,
                priority: -1,
                layer_order: 0,
            });
        }
        Ok(())
    }

    /// `name` may be a friendly alias (`fog_density`), a RAGE `TcVarInfo` name, or `0x` hash.
    pub fn set_var(&mut self, name: &str, value: f32) -> Result<(), String> {
        self.set_var_full(name, value, 1.0, "replace", None)
    }

    pub fn set_var_full(
        &mut self,
        name: &str,
        value: f32,
        alpha: f32,
        blend: &str,
        priority: Option<i32>,
    ) -> Result<(), String> {
        if !value.is_finite() {
            return Err("var value must be a finite float".into());
        }
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err("var alpha must be a finite float in [0, 1]".into());
        }
        let blend_canon = canonical_blend(blend).ok_or_else(|| {
            "var blend must be one of replace|add|multiply|min|max".to_string()
        })?;
        let hash = resolve_timecycle_var_hash(name);
        if hash == 0 {
            return Err(format!("invalid var key '{name}'"));
        }
        let stored_name = find_tc_var(name)
            .map(|v| v.rage_name.to_string())
            .unwrap_or_else(|| name.to_string());
        if stored_name.len() > 128 {
            return Err("var name must be at most 128 bytes".into());
        }
        if self.vars.iter().any(|v| v.hash == hash && v.name != stored_name) {
            return Err(format!("duplicate var hash for key '{name}'"));
        }
        if self.vars.len() >= TC_MAX_VARS && self.vars.iter().all(|v| v.hash != hash) {
            return Err("vars exceeds max limit (256)".into());
        }
        if let Some(existing) = self.vars.iter_mut().find(|v| v.hash == hash) {
            existing.value = value;
            existing.alpha = alpha;
            existing.blend = blend_canon;
            existing.priority = priority;
            existing.name = stored_name;
        } else {
            self.vars.push(TimeCycleVarEdit {
                name: stored_name,
                hash,
                value,
                alpha,
                blend: blend_canon,
                priority,
            });
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_layer_id(&self.id) {
            return Err("invalid id".into());
        }
        if self.name.len() > 128 {
            return Err("invalid name field".into());
        }
        if !self.fade_in.is_finite() || !(0.0..=TC_MAX_FADE).contains(&self.fade_in) {
            return Err("fade_in must be in [0, 3600] seconds".into());
        }
        if !self.fade_out.is_finite() || !(0.0..=TC_MAX_FADE).contains(&self.fade_out) {
            return Err("fade_out must be in [0, 3600] seconds".into());
        }
        if self.modifiers.is_empty() && self.vars.is_empty() {
            return Err("preset must declare at least one modifier or var override".into());
        }
        if self.modifiers.len() > TC_MAX_MODIFIERS {
            return Err("modifiers exceeds max limit (32)".into());
        }
        if self.vars.len() > TC_MAX_VARS {
            return Err("vars exceeds max limit (256)".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        for var in &self.vars {
            if !seen.insert(var.hash) {
                return Err("duplicate var hash in preset".into());
            }
            if !var.value.is_finite() || !(0.0..=1.0).contains(&var.alpha) {
                return Err("var out of range".into());
            }
        }
        for m in &self.modifiers {
            if m.hash == 0 || !m.strength.is_finite() || !(0.0..=TC_MAX_STRENGTH).contains(&m.strength) {
                return Err("modifier out of range".into());
            }
            if m.priority < -1 {
                return Err("modifier priority must be >= -1".into());
            }
        }
        Ok(())
    }

    /// JSON object the core parser accepts.
    pub fn to_json_value(&self) -> Result<Value, String> {
        self.validate()?;
        let mut vars = Map::new();
        for var in &self.vars {
            let simple = (var.alpha - 1.0).abs() < f32::EPSILON
                && var.blend == "replace"
                && var.priority.is_none();
            if simple {
                vars.insert(var.name.clone(), json!(var.value));
            } else {
                let mut obj = Map::new();
                obj.insert("value".into(), json!(var.value));
                obj.insert("alpha".into(), json!(var.alpha));
                obj.insert("blend".into(), json!(var.blend));
                if let Some(p) = var.priority {
                    obj.insert("priority".into(), json!(p));
                }
                vars.insert(var.name.clone(), Value::Object(obj));
            }
        }
        let modifiers: Vec<Value> = self
            .modifiers
            .iter()
            .map(|m| {
                json!({
                    "name": m.name,
                    "hash": m.hash,
                    "strength": m.strength,
                    "priority": m.priority,
                    "layer_order": m.layer_order,
                })
            })
            .collect();
        Ok(json!({
            "schema": TC_SCHEMA,
            "id": self.id,
            "name": self.name,
            "priority": self.priority,
            "fade_in": self.fade_in,
            "fade_out": self.fade_out,
            "enabled": self.enabled,
            "modifiers": modifiers,
            "vars": vars,
        }))
    }

    pub fn to_json_string(&self) -> Result<String, String> {
        let value = self.to_json_value()?;
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > 64 * 1024 {
            return Err("file exceeds 64 KiB cap".into());
        }
        if text.as_bytes().first() == Some(&0xEF) {
            return Err("BOM is not allowed".into());
        }
        if text.as_bytes().contains(&0) {
            return Err("NUL byte in JSON".into());
        }
        let value: Value = serde_json::from_str(text).map_err(|e| format!("malformed json: {e}"))?;
        let obj = value.as_object().ok_or("root JSON value must be an object")?;
        let schema = obj.get("schema").and_then(|v| v.as_str()).ok_or("missing string 'schema' field")?;
        if schema != TC_SCHEMA {
            return Err(format!("unsupported schema '{schema}' (expected '{TC_SCHEMA}')"));
        }
        let id = obj.get("id").and_then(|v| v.as_str()).ok_or("missing valid 'id'")?;
        let mut preset = TimeCyclePreset::new(id)?;
        if let Some(name) = obj.get("name") {
            let name = name.as_str().ok_or("invalid 'name' field")?;
            if name.len() > 128 {
                return Err("invalid 'name' field".into());
            }
            preset.name = name.to_string();
        }
        if let Some(p) = obj.get("priority") {
            preset.priority = json_i32(p).ok_or("'priority' must be an integer")?;
        }
        if let Some(v) = obj.get("fade_in") {
            preset.fade_in = json_f32(v).filter(|n| (0.0..=TC_MAX_FADE).contains(n))
                .ok_or("'fade_in' must be in [0, 3600] seconds")?;
        }
        if let Some(v) = obj.get("fade_out") {
            preset.fade_out = json_f32(v).filter(|n| (0.0..=TC_MAX_FADE).contains(n))
                .ok_or("'fade_out' must be in [0, 3600] seconds")?;
        }
        if let Some(v) = obj.get("enabled") {
            preset.enabled = v.as_bool().ok_or("'enabled' must be a boolean")?;
        }
        if let Some(mods) = obj.get("modifiers") {
            let arr = mods.as_array().ok_or("'modifiers' must be an array")?;
            if arr.len() > TC_MAX_MODIFIERS {
                return Err("'modifiers' exceeds max limit (32)".into());
            }
            for entry in arr {
                let e = entry.as_object().ok_or("modifier entry must be an object")?;
                let mut name = String::new();
                let mut hash = 0u32;
                if let Some(n) = e.get("name") {
                    name = n.as_str().filter(|s| !s.is_empty() && s.len() <= 128)
                        .ok_or("modifier 'name' must be a non-empty string")?
                        .to_string();
                    hash = parse_hex_u32(&name).unwrap_or_else(|| timecycle_joaat(&name));
                }
                if let Some(h) = e.get("hash") {
                    let explicit = json_hash(h).ok_or("modifier 'hash' must be a non-zero u32 or '0x...' hex string")?;
                    if hash != 0 && hash != explicit {
                        return Err("modifier 'name' and 'hash' disagree".into());
                    }
                    hash = explicit;
                }
                if hash == 0 {
                    return Err("modifier entry requires 'name' or 'hash'".into());
                }
                let strength = match e.get("strength") {
                    Some(s) => json_f32(s).filter(|n| (0.0..=TC_MAX_STRENGTH).contains(n))
                        .ok_or("modifier 'strength' must be in [0, 10]")?,
                    None => 1.0,
                };
                let priority = match e.get("priority") {
                    Some(p) => {
                        let n = json_i32(p).ok_or("modifier 'priority' must be >= -1")?;
                        if n < -1 {
                            return Err("modifier 'priority' must be >= -1".into());
                        }
                        n
                    }
                    None => -1,
                };
                let layer_order = match e.get("layer_order") {
                    Some(p) => json_i32(p).ok_or("modifier 'layer_order' must be an integer")?,
                    None => 0,
                };
                preset.modifiers.push(TimeCycleModifier {
                    name,
                    hash,
                    strength,
                    priority,
                    layer_order,
                });
            }
        }
        if let Some(vars) = obj.get("vars") {
            if let Some(map) = vars.as_object() {
                if map.len() > TC_MAX_VARS {
                    return Err("'vars' exceeds max limit (256)".into());
                }
                for (k, v) in map {
                    push_var_from_json(&mut preset, k, v)?;
                }
            } else if let Some(arr) = vars.as_array() {
                if arr.len() > TC_MAX_VARS {
                    return Err("'vars' exceeds max limit (256)".into());
                }
                for entry in arr {
                    let e = entry.as_object().ok_or("var array entry must be an object")?;
                    let name = e.get("name").and_then(|n| n.as_str()).unwrap_or("");
                    if name.is_empty() && e.get("hash").is_none() {
                        return Err("var entry requires 'name' or 'hash'".into());
                    }
                    let key = if name.is_empty() {
                        match e.get("hash").and_then(json_hash) {
                            Some(h) => format!("0x{h:08X}"),
                            None => return Err("var 'hash' must be a non-zero u32 or '0x...' hex string".into()),
                        }
                    } else {
                        name.to_string()
                    };
                    push_var_from_json(&mut preset, &key, entry)?;
                }
            } else {
                return Err("'vars' must be an object or array".into());
            }
        }
        preset.validate()?;
        Ok(preset)
    }
}

fn push_var_from_json(preset: &mut TimeCyclePreset, key: &str, v: &Value) -> Result<(), String> {
    match v {
        Value::Number(_) => {
            let value = json_f32(v).ok_or_else(|| format!("var '{key}' value must be a finite float"))?;
            preset.set_var(key, value)
        }
        Value::Object(_) => {
            let value = v.get("value").and_then(json_f32)
                .ok_or("var entry requires a finite numeric 'value'")?;
            let alpha = match v.get("alpha") {
                Some(a) => json_f32(a).filter(|n| (0.0..=1.0).contains(n))
                    .ok_or("var 'alpha' must be a finite float in [0, 1]")?,
                None => 1.0,
            };
            let blend = match v.get("blend") {
                Some(b) => b.as_str().ok_or("var 'blend' must be one of replace|add|multiply|min|max")?,
                None => "replace",
            };
            let priority = match v.get("priority") {
                Some(p) => Some(json_i32(p).ok_or("var 'priority' must be an integer")?),
                None => None,
            };
            preset.set_var_full(key, value, alpha, blend, priority)
        }
        _ => Err(format!("var '{key}' must be a number or {{value, blend, alpha, priority}}")),
    }
}

fn canonical_blend(text: &str) -> Option<&'static str> {
    if eq_ignore_ascii(text, "replace") || eq_ignore_ascii(text, "lerp") || eq_ignore_ascii(text, "set") {
        Some("replace")
    } else if eq_ignore_ascii(text, "add") || eq_ignore_ascii(text, "offset") {
        Some("add")
    } else if eq_ignore_ascii(text, "multiply") || eq_ignore_ascii(text, "mul") || eq_ignore_ascii(text, "scale") {
        Some("multiply")
    } else if eq_ignore_ascii(text, "min") {
        Some("min")
    } else if eq_ignore_ascii(text, "max") {
        Some("max")
    } else {
        None
    }
}

fn json_f32(v: &Value) -> Option<f32> {
    let n = v.as_f64()?;
    if !n.is_finite() || n.abs() > f32::MAX as f64 {
        return None;
    }
    let f = n as f32;
    f.is_finite().then_some(f)
}

fn json_i32(v: &Value) -> Option<i32> {
    if let Some(i) = v.as_i64() {
        i32::try_from(i).ok()
    } else if let Some(n) = v.as_f64() {
        if n.fract() == 0.0 && n >= i32::MIN as f64 && n <= i32::MAX as f64 {
            Some(n as i32)
        } else {
            None
        }
    } else {
        None
    }
}

fn json_hash(v: &Value) -> Option<u32> {
    match v {
        Value::Number(n) => {
            let i = n.as_u64()?;
            if i == 0 || i > u32::MAX as u64 {
                None
            } else {
                Some(i as u32)
            }
        }
        Value::String(s) => {
            let h = parse_hex_u32(s)?;
            (h != 0).then_some(h)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponScalar {
    F32,
    I32,
    U32,
}

#[derive(Debug, Clone, Copy)]
pub struct WeaponField {
    pub name: &'static str,
    pub scalar: WeaponScalar,
    pub min: f64,
    pub max: f64,
}

pub const WEAPON_FIELDS: &[WeaponField] = &[
    WeaponField { name: "damage", scalar: WeaponScalar::F32, min: 0.0, max: 100000.0 },
    WeaponField { name: "damage_falloff_range_scale", scalar: WeaponScalar::F32, min: 0.01, max: 100.0 },
    WeaponField { name: "clip_size", scalar: WeaponScalar::I32, min: 0.0, max: 10000.0 },
    WeaponField { name: "bullets_in_batch", scalar: WeaponScalar::U32, min: 1.0, max: 64.0 },
    WeaponField { name: "max_penetrations", scalar: WeaponScalar::U32, min: 0.0, max: 32.0 },
    WeaponField { name: "batch_spread", scalar: WeaponScalar::F32, min: 0.0, max: 45.0 },
    WeaponField { name: "time_between_shots", scalar: WeaponScalar::F32, min: 0.0, max: 30.0 },
    WeaponField { name: "cooldown_time", scalar: WeaponScalar::F32, min: 0.0, max: 30.0 },
    WeaponField { name: "lock_on_range", scalar: WeaponScalar::F32, min: 0.0, max: 5000.0 },
    WeaponField { name: "lock_on_range_in_vehicle", scalar: WeaponScalar::F32, min: 0.0, max: 5000.0 },
    WeaponField { name: "weapon_range", scalar: WeaponScalar::F32, min: 0.0, max: 10000.0 },
    WeaponField { name: "vehicle_weapon_range", scalar: WeaponScalar::F32, min: 0.0, max: 10000.0 },
    WeaponField { name: "accuracy_spread", scalar: WeaponScalar::F32, min: 0.0, max: 90.0 },
    WeaponField { name: "run_and_gun_accuracy_modifier", scalar: WeaponScalar::F32, min: 0.0, max: 20.0 },
    WeaponField { name: "accuracy_falloff_range_start", scalar: WeaponScalar::F32, min: 0.0, max: 5000.0 },
    WeaponField { name: "accuracy_falloff_range_end", scalar: WeaponScalar::F32, min: 0.0, max: 5000.0 },
    WeaponField { name: "accuracy_falloff_min", scalar: WeaponScalar::F32, min: 0.0, max: 10.0 },
    WeaponField { name: "recoil_accuracy_min", scalar: WeaponScalar::F32, min: 0.0, max: 90.0 },
    WeaponField { name: "recoil_accuracy_max", scalar: WeaponScalar::F32, min: 0.0, max: 90.0 },
    WeaponField { name: "recoil_error_time", scalar: WeaponScalar::F32, min: 0.0, max: 60.0 },
    WeaponField { name: "recoil_recovery_rate", scalar: WeaponScalar::F32, min: 0.0, max: 100.0 },
    WeaponField { name: "recoil_accuracy_headshot_ai", scalar: WeaponScalar::F32, min: 0.0, max: 100.0 },
    WeaponField { name: "recoil_accuracy_headshot_player", scalar: WeaponScalar::F32, min: 0.0, max: 100.0 },
    WeaponField { name: "force", scalar: WeaponScalar::F32, min: 0.0, max: 100000.0 },
    WeaponField { name: "force_falloff_range_start", scalar: WeaponScalar::F32, min: 0.0, max: 5000.0 },
    WeaponField { name: "force_falloff_range_end", scalar: WeaponScalar::F32, min: 0.0, max: 5000.0 },
    WeaponField { name: "force_falloff_min", scalar: WeaponScalar::F32, min: 0.0, max: 1.0 },
    WeaponField { name: "force_max_strength_mult", scalar: WeaponScalar::F32, min: 0.0, max: 10000.0 },
    WeaponField { name: "ammo_force_modifier", scalar: WeaponScalar::F32, min: -1.0, max: 100.0 },
    WeaponField { name: "ballistics_force_modifier", scalar: WeaponScalar::F32, min: 0.0, max: 100.0 },
    WeaponField { name: "vehicle_impact_force", scalar: WeaponScalar::F32, min: 0.0, max: 100000.0 },
    WeaponField { name: "fire_type", scalar: WeaponScalar::U32, min: 0.0, max: 4.0 },
    WeaponField { name: "weapon_flags", scalar: WeaponScalar::U32, min: 0.0, max: 4294967295.0 },
];

const WEAPON_ALIASES: &[(&str, &str)] = &[
    ("range", "weapon_range"),
    ("spread", "accuracy_spread"),
    ("pellets", "bullets_in_batch"),
    ("penetration", "max_penetrations"),
    ("fire_delay", "time_between_shots"),
    ("impulse", "force"),
    ("recoil_accuracy_to_allow_headshot_ai", "recoil_accuracy_headshot_ai"),
    ("recoil_accuracy_to_allow_headshot_player", "recoil_accuracy_headshot_player"),
    ("AccuracySpread", "accuracy_spread"),
    ("LockOnRange", "lock_on_range"),
    ("BatchSpread", "batch_spread"),
];

pub fn find_weapon_field(name: &str) -> Option<&'static WeaponField> {
    WEAPON_FIELDS.iter().find(|f| eq_ignore_ascii(f.name, name)).or_else(|| {
        WEAPON_ALIASES.iter().find(|(alias, _)| eq_ignore_ascii(alias, name)).and_then(|(_, canon)| {
            WEAPON_FIELDS.iter().find(|f| f.name == *canon)
        })
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeaponFieldEdit {
    pub field: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeaponTuningPreset {
    pub id: String,
    pub name: String,
    pub weapon: String,
    pub fields: Vec<WeaponFieldEdit>,
}

impl WeaponTuningPreset {
    pub fn new(id: impl Into<String>, weapon: impl Into<String>) -> Result<Self, String> {
        let id = id.into();
        if !valid_package_token(&id) {
            return Err("invalid weapon preset id".into());
        }
        let weapon = weapon.into();
        if weapon.is_empty() || weapon.len() > 128 {
            return Err("weapon name is required".into());
        }
        Ok(Self {
            name: id.clone(),
            id,
            weapon,
            fields: Vec::new(),
        })
    }

    pub fn set_field(&mut self, name: &str, value: f64) -> Result<(), String> {
        let field = find_weapon_field(name).ok_or_else(|| format!("unknown weapon field '{name}'"))?;
        if !value.is_finite() || value < field.min || value > field.max {
            return Err(format!(
                "field '{}' must be in [{}, {}]",
                field.name, field.min, field.max
            ));
        }
        if matches!(field.scalar, WeaponScalar::I32 | WeaponScalar::U32) && value.fract() != 0.0 {
            return Err(format!("field '{}' must be an integer", field.name));
        }
        if let Some(existing) = self.fields.iter_mut().find(|f| f.field == field.name) {
            existing.value = value;
        } else {
            self.fields.push(WeaponFieldEdit {
                field: field.name.to_string(),
                value,
            });
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.fields.is_empty() {
            return Err("weapon preset needs at least one field".into());
        }
        for edit in &self.fields {
            let field = find_weapon_field(&edit.field).ok_or_else(|| format!("unknown weapon field '{}'", edit.field))?;
            if edit.field != field.name {
                return Err("weapon field must be stored under its canonical name".into());
            }
            if !edit.value.is_finite() || edit.value < field.min || edit.value > field.max {
                return Err(format!("field '{}' out of range", field.name));
            }
        }
        Ok(())
    }

    pub fn to_json_value(&self) -> Result<Value, String> {
        self.validate()?;
        let mut fields = Map::new();
        for edit in &self.fields {
            fields.insert(edit.field.clone(), json!(edit.value));
        }
        Ok(json!({
            "schema": WEAPON_SCHEMA,
            "id": self.id,
            "name": self.name,
            "weapon": self.weapon,
            "game_build": "1.0.2.1",
            "fields": fields,
        }))
    }

    pub fn to_json_string(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.to_json_value()?).map_err(|e| e.to_string())
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let obj = value.as_object().ok_or("root must be an object")?;
        let schema = obj.get("schema").and_then(|v| v.as_str()).ok_or("missing schema")?;
        if schema != WEAPON_SCHEMA {
            return Err(format!("unsupported schema '{schema}'"));
        }
        let id = obj.get("id").and_then(|v| v.as_str()).ok_or("missing id")?;
        let weapon = obj.get("weapon").and_then(|v| v.as_str()).ok_or("missing weapon")?;
        let mut preset = Self::new(id, weapon)?;
        if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
            preset.name = name.to_string();
        }
        let fields = obj.get("fields").and_then(|v| v.as_object()).ok_or("fields must be an object")?;
        for (k, v) in fields {
            let n = v.as_f64().ok_or_else(|| format!("field '{k}' must be a number"))?;
            preset.set_field(k, n)?;
        }
        preset.validate()?;
        Ok(preset)
    }
}

fn valid_package_token(id: &str) -> bool {
    valid_layer_id(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joaat_matches_verified_hashes() {
        assert_eq!(timecycle_joaat("light_dir_col_r"), 0xEB32E536);
        assert_eq!(timecycle_joaat("local_atmosphere_fog_density"), 0x1FB58908);
        assert_eq!(timecycle_joaat("postfx_intensity_bloom"), 0x5023E4B8);
        assert_eq!(timecycle_joaat("postfx_exposure"), 0xE23A8279);
        assert_eq!(timecycle_joaat("maximum_wetness"), 0x6BE7BF59);
        assert_eq!(resolve_timecycle_var_hash("fog_density"), 0x1FB58908);
        assert_eq!(resolve_timecycle_var_hash("FOG_DENSITY"), 0x1FB58908);
        assert_eq!(resolve_timecycle_var_hash("0x1FB58908"), 0x1FB58908);
        assert!(search_tc_vars("vignette").iter().any(|v| v.alias == "vignette"));
    }

    #[test]
    fn timecycle_json_roundtrip_matches_schema() {
        let mut preset = TimeCyclePreset::new("noon").unwrap();
        preset.set_modifier("underwater", 0.4).unwrap();
        preset.set_var("bloom", 1.2).unwrap();
        preset.set_var_full("exposure", -0.25, 0.5, "add", Some(2)).unwrap();
        let text = preset.to_json_string().unwrap();
        assert!(text.contains("\"schema\": \"vise.timecycle.v1\""));
        let parsed = TimeCyclePreset::parse(&text).unwrap();
        assert_eq!(parsed.id, "noon");
        assert_eq!(parsed.vars.len(), 2);
        let bloom = parsed.vars.iter().find(|v| v.name == "postfx_intensity_bloom").unwrap();
        assert!((bloom.value - 1.2).abs() < 1e-5);
        assert!(TimeCyclePreset::parse(r#"{"schema":"vise.timecycle.v2","id":"x","vars":{"bloom":1}}"#).is_err());
        assert!(TimeCyclePreset::parse(r#"{"schema":"vise.timecycle.v1","id":"x"}"#).is_err());
        assert!(TimeCyclePreset::new("../escape").is_err());
    }

    #[test]
    fn weapon_alias_and_range() {
        let mut preset = WeaponTuningPreset::new("pistol_tune", "WEAPON_PISTOL").unwrap();
        preset.set_field("range", 120.0).unwrap();
        preset.set_field("damage", 40.0).unwrap();
        preset.set_field("pellets", 1.0).unwrap();
        assert!(preset.set_field("clip_size", 1.5).is_err());
        assert!(preset.set_field("damage", -1.0).is_err());
        assert!(preset.set_field("not_a_field", 1.0).is_err());
        let text = preset.to_json_string().unwrap();
        assert!(text.contains("vise.weapon.tuning.v1"));
        assert!(text.contains("\"game_build\": \"1.0.2.1\""));
        let parsed = WeaponTuningPreset::parse(&text).unwrap();
        assert_eq!(parsed.fields.iter().find(|f| f.field == "weapon_range").unwrap().value, 120.0);
    }
}
