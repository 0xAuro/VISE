//! `.zmap` entity table. `CEntityDef` is 0x90 bytes: model hash64 at `+0x20`,
//! position vec3 at `+0x38`, archetype hash32 at `+0x44`, LOD parent i16 at `+0x5C`.

use serde::{Deserialize, Serialize};
use vise_studio_api::{EntityDefDto, StudioResult, TransformDto};

use crate::{invalid, need};

pub const ENTITY_STRIDE: usize = 0x90;
const OFF_FLAGS: usize = 0x00;
const OFF_MODEL: usize = 0x20;
const OFF_POS: usize = 0x38;
const OFF_ARCH: usize = 0x44;
const OFF_LOD: usize = 0x5C;

#[derive(Debug, Clone, PartialEq)]
pub struct ZmapInspect {
    pub magic: String,
    pub version: u32,
    pub entities: Vec<EntityDefDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlacementFile {
    pub kind: String,
    pub entities: Vec<EntityDefDto>,
}

/// Read `count` records of stride `0x90` beginning at `offset`.
pub fn read_entity_table(data: &[u8], offset: usize, count: usize) -> StudioResult<Vec<EntityDefDto>> {
    let bytes = count.saturating_mul(ENTITY_STRIDE);
    need(data, offset, bytes)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = offset + i * ENTITY_STRIDE;
        out.push(decode_entity(&data[at..at + ENTITY_STRIDE], i));
    }
    Ok(out)
}

pub fn inspect_zmap(data: &[u8]) -> StudioResult<ZmapInspect> {
    if data.len() >= 16 && &data[..4] == b"RSC8" {
        let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
        let payload = &data[16..];
        let (offset, count) = locate_table(payload)?;
        let entities = read_entity_table(payload, offset, count)?;
        return Ok(ZmapInspect {
            magic: "RSC8".into(),
            version,
            entities,
        });
    }
    let (offset, count) = locate_table(data)?;
    let entities = read_entity_table(data, offset, count)?;
    Ok(ZmapInspect {
        magic: "CEntityDef".into(),
        version: 0,
        entities,
    })
}

/// A leading `u32 count`, `u32 offset` directory, or a bare run of 0x90 records.
fn locate_table(data: &[u8]) -> StudioResult<(usize, usize)> {
    if data.len() >= 8 {
        let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        if count > 0
            && offset >= 8
            && count < 1_000_000
            && offset.saturating_add(count.saturating_mul(ENTITY_STRIDE)) <= data.len()
        {
            return Ok((offset, count));
        }
    }
    if data.len() >= ENTITY_STRIDE && data.len() % ENTITY_STRIDE == 0 {
        return Ok((0, data.len() / ENTITY_STRIDE));
    }
    Err(invalid(
        "zmap payload has no CEntityDef directory or 0x90-aligned table",
    ))
}

fn decode_entity(rec: &[u8], index: usize) -> EntityDefDto {
    let model = u64::from_le_bytes(rec[OFF_MODEL..OFF_MODEL + 8].try_into().unwrap());
    let arch = u32::from_le_bytes(rec[OFF_ARCH..OFF_ARCH + 4].try_into().unwrap());
    let flags = u32::from_le_bytes(rec[OFF_FLAGS..OFF_FLAGS + 4].try_into().unwrap());
    let lod = i16::from_le_bytes(rec[OFF_LOD..OFF_LOD + 2].try_into().unwrap());
    let translation = [
        f32::from_le_bytes(rec[OFF_POS..OFF_POS + 4].try_into().unwrap()),
        f32::from_le_bytes(rec[OFF_POS + 4..OFF_POS + 8].try_into().unwrap()),
        f32::from_le_bytes(rec[OFF_POS + 8..OFF_POS + 12].try_into().unwrap()),
    ];
    EntityDefDto {
        name: format!("0x{model:016X}"),
        archetype: format!("0x{arch:08X}"),
        transform: TransformDto {
            translation,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        },
        lod: Some(format!("{lod}")),
        flags,
    }
    .named_index(index)
}

trait NameFallback {
    fn named_index(self, index: usize) -> Self;
}

impl NameFallback for EntityDefDto {
    fn named_index(mut self, index: usize) -> Self {
        if self.name == "0x0000000000000000" {
            self.name = format!("entity_{index}");
        }
        self
    }
}

pub fn placements_to_json(entities: &[EntityDefDto]) -> StudioResult<String> {
    let file = PlacementFile {
        kind: "vise.placement.v1".into(),
        entities: entities.to_vec(),
    };
    serde_json::to_string_pretty(&file).map_err(|e| invalid(e.to_string()))
}

pub fn placements_from_json(text: &str) -> StudioResult<Vec<EntityDefDto>> {
    let file: PlacementFile = serde_json::from_str(text).map_err(|e| invalid(e.to_string()))?;
    if file.kind != "vise.placement.v1" {
        return Err(invalid(format!("placement kind {}", file.kind)));
    }
    Ok(file.entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_record() -> Vec<u8> {
        let mut rec = vec![0u8; ENTITY_STRIDE];
        rec[0..4].copy_from_slice(&0x11u32.to_le_bytes());
        rec[OFF_MODEL..OFF_MODEL + 8].copy_from_slice(&0xF7FE_3C8F_0050_D615u64.to_le_bytes());
        let pos = [-6414.08f32, 4121.82, 20.8877];
        for (i, v) in pos.iter().enumerate() {
            rec[OFF_POS + i * 4..OFF_POS + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        rec[OFF_ARCH..OFF_ARCH + 4].copy_from_slice(&0x615B_233Du32.to_le_bytes());
        rec[OFF_LOD..OFF_LOD + 2].copy_from_slice(&24i16.to_le_bytes());
        rec
    }

    #[test]
    fn reads_directory_and_roundtrips_json() {
        let rec = one_record();
        let mut data = vec![0u8; 8];
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        data[4..8].copy_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&rec);
        let report = inspect_zmap(&data).unwrap();
        assert_eq!(report.entities.len(), 1);
        let e = &report.entities[0];
        assert_eq!(e.name, "0xF7FE3C8F0050D615");
        assert_eq!(e.archetype, "0x615B233D");
        assert_eq!(e.flags, 0x11);
        assert_eq!(e.lod.as_deref(), Some("24"));
        assert!((e.transform.translation[0] + 6414.08).abs() < 0.001);
        let json = placements_to_json(&report.entities).unwrap();
        let back = placements_from_json(&json).unwrap();
        assert_eq!(back[0].name, e.name);
        assert_eq!(back[0].flags, e.flags);
    }

    #[test]
    fn rsc8_wrapper_skips_header() {
        let rec = one_record();
        let mut data = b"RSC8".to_vec();
        data.extend_from_slice(&0x2Fu32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&rec);
        let report = inspect_zmap(&data).unwrap();
        assert_eq!(report.magic, "RSC8");
        assert_eq!(report.version, 0x2F);
        assert_eq!(report.entities[0].archetype, "0x615B233D");
    }
}
