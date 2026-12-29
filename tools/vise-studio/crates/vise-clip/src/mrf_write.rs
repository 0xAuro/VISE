//! Clean-room MoVE v19 `.mrf` binary compiler for add-on animation graphs.
//!
//! Produces a raw MoVE v19 file (not RSC8) compatible with `NetworkDefStore`
//! and `vise-vfs` add-on mounting (`mods/stream/addon/<name>.mrf`), using the
//! verified pointer-table state machine + per-state transition block layout.

use std::collections::{HashMap, HashSet};
use vise_hash::joaat32;
use vise_studio_api::{StudioError, StudioResult};

#[derive(Debug, Clone)]
pub struct MrfCompileSignal {
    pub name: String,
    pub kind: String, // "bool" | "float" | "int" | "hash" | "event"
}

#[derive(Debug, Clone)]
pub struct MrfCompileState {
    pub id: String,
    pub clip: String,
}

#[derive(Debug, Clone)]
pub struct MrfCompileGuard {
    pub signal: String,
    pub op: String,
    pub bool_val: Option<bool>,
    pub num_val: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct MrfCompileTransition {
    pub from: String,
    pub to: String,
    pub event: String,
    pub guards: Vec<MrfCompileGuard>,
    pub blend_time: f32,
    pub exit_time: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct MrfCompileSpec {
    pub name: String,
    pub default_state: String,
    pub signals: Vec<MrfCompileSignal>,
    pub states: Vec<MrfCompileState>,
    pub transitions: Vec<MrfCompileTransition>,
}

fn name_or_hex_hash(text: &str) -> u32 {
    let trimmed = text.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        if !hex.is_empty() && hex.len() <= 8 {
            if let Ok(v) = u32::from_str_radix(hex, 16) {
                return v;
            }
        }
    }
    joaat32(trimmed)
}

fn put_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn put_i32(buf: &mut Vec<u8>, v: i32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn encode_conditions(tr: &MrfCompileTransition) -> Vec<u8> {
    let mut out = Vec::new();
    if !tr.event.trim().is_empty() {
        let h = name_or_hex_hash(&tr.event);
        put_u16(&mut out, 2); // OnRequest
        put_u16(&mut out, 0);
        put_u32(&mut out, h);
    }
    for g in &tr.guards {
        if g.signal.trim().is_empty() {
            continue;
        }
        let h = name_or_hex_hash(&g.signal);
        if let Some(b) = g.bool_val {
            let want_true = if g.op == "!=" || g.op == "~=" { !b } else { b };
            put_u16(&mut out, 3); // OnFlag
            put_u16(&mut out, if want_true { 0 } else { 1 });
            put_u32(&mut out, h);
        } else if let Some(v) = g.num_val {
            if !v.is_finite() {
                continue;
            }
            match g.op.as_str() {
                ">" => {
                    put_u16(&mut out, 5);
                    put_u16(&mut out, 0);
                    put_u32(&mut out, h);
                    put_u32(&mut out, (v as f32).to_bits());
                }
                ">=" => {
                    put_u16(&mut out, 6);
                    put_u16(&mut out, 0);
                    put_u32(&mut out, h);
                    put_u32(&mut out, (v as f32).to_bits());
                }
                "<" => {
                    put_u16(&mut out, 7);
                    put_u16(&mut out, 0);
                    put_u32(&mut out, h);
                    put_u32(&mut out, (v as f32).to_bits());
                }
                "<=" => {
                    put_u16(&mut out, 8);
                    put_u16(&mut out, 0);
                    put_u32(&mut out, h);
                    put_u32(&mut out, (v as f32).to_bits());
                }
                "==" => {
                    put_u16(&mut out, 9);
                    put_u16(&mut out, 0);
                    put_u32(&mut out, h);
                    put_i32(&mut out, v.round() as i32);
                }
                "!=" | "~=" => {
                    put_u16(&mut out, 10);
                    put_u16(&mut out, 0);
                    put_u32(&mut out, h);
                    put_i32(&mut out, v.round() as i32);
                }
                _ => {}
            }
        }
    }
    if let Some(exit) = tr.exit_time {
        if exit.is_finite() {
            put_u16(&mut out, 12); // LifetimeGreaterThan
            put_u16(&mut out, 0);
            put_u32(&mut out, exit.clamp(0.0, 1.0).to_bits());
        }
    }
    out
}

/// Compile a MoVE v19 state machine spec into raw `.mrf` bytes.
pub fn compile_mrf_graph(spec: &MrfCompileSpec) -> StudioResult<Vec<u8>> {
    let graph_name = spec.name.trim();
    if graph_name.is_empty() {
        return Err(StudioError::invalid_format("MoVE graph name is empty"));
    }
    if spec.states.is_empty() {
        return Err(StudioError::invalid_format(
            "MoVE graph needs at least one state",
        ));
    }
    if spec.states.len() > 255 {
        return Err(StudioError::invalid_format(
            "MoVE state machine supports at most 255 states",
        ));
    }

    // Order states with default_state first so index 0 is the entry state.
    let mut ordered: Vec<&MrfCompileState> = Vec::with_capacity(spec.states.len());
    if let Some(def) = spec.states.iter().find(|s| s.id == spec.default_state) {
        ordered.push(def);
    }
    for s in &spec.states {
        if !ordered.iter().any(|o| o.id == s.id) {
            ordered.push(s);
        }
    }
    let state_index: HashMap<&str, usize> = ordered
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();

    // Collect signal tables: arrA (requests), arrB (bool flags), countC (typed defs).
    let mut arr_a: Vec<u32> = Vec::new();
    let mut arr_b: Vec<u32> = Vec::new();
    let mut defs: Vec<(u32, u8)> = Vec::new();
    let mut seen_a: HashSet<u32> = HashSet::new();
    let mut seen_b: HashSet<u32> = HashSet::new();
    let mut seen_def: HashSet<u32> = HashSet::new();

    for sig in &spec.signals {
        if sig.name.trim().is_empty() {
            continue;
        }
        let h = name_or_hex_hash(&sig.name);
        let raw_kind = match sig.kind.as_str() {
            "bool" | "boolean" => {
                if seen_b.insert(h) {
                    arr_b.push(h);
                }
                0u8
            }
            "float" | "number" => 1u8,
            "int" | "integer" => 2u8,
            "hash" => 4u8,
            "event" | "trigger" | "request" => {
                if seen_a.insert(h) {
                    arr_a.push(h);
                }
                7u8
            }
            _ => 1u8,
        };
        if seen_def.insert(h) {
            defs.push((h, raw_kind));
        }
    }

    // Group outgoing transitions per state (expanding wildcard "*" across all other states).
    let mut outgoing: Vec<Vec<(usize, &MrfCompileTransition, Vec<u8>)>> =
        vec![Vec::new(); ordered.len()];
    for tr in &spec.transitions {
        let Some(&to_idx) = state_index.get(tr.to.as_str()) else {
            continue;
        };
        let cond_bytes = encode_conditions(tr);
        // Ensure referenced event / bool signals appear in arrA / arrB.
        if !tr.event.trim().is_empty() {
            let h = name_or_hex_hash(&tr.event);
            if seen_a.insert(h) {
                arr_a.push(h);
            }
            if seen_def.insert(h) {
                defs.push((h, 7));
            }
        }
        for g in &tr.guards {
            if g.signal.trim().is_empty() {
                continue;
            }
            let h = name_or_hex_hash(&g.signal);
            if g.bool_val.is_some() {
                if seen_b.insert(h) {
                    arr_b.push(h);
                }
                if seen_def.insert(h) {
                    defs.push((h, 0));
                }
            }
        }
        if tr.from == "*" {
            for from_idx in 0..ordered.len() {
                if from_idx != to_idx && outgoing[from_idx].len() < 255 {
                    outgoing[from_idx].push((to_idx, tr, cond_bytes.clone()));
                }
            }
        } else if let Some(&from_idx) = state_index.get(tr.from.as_str()) {
            if from_idx != to_idx && outgoing[from_idx].len() < 255 {
                outgoing[from_idx].push((to_idx, tr, cond_bytes));
            }
        }
    }

    // Compute exact byte offsets inside the node stream:
    // 0x00: Root StateMachine (type 1): 0x58 + child_count * 8 bytes.
    let child_cnt = ordered.len();
    let sm_len = 0x58 + child_cnt * 8;
    let mut state_offsets = Vec::with_capacity(child_cnt);
    let mut cursor = sm_len;
    const RECORD_BYTES: usize = 28;
    const CLIP_LEAF_BYTES: usize = 32;

    for (idx, _) in ordered.iter().enumerate() {
        state_offsets.push(cursor);
        let trans_bytes: usize = outgoing[idx]
            .iter()
            .map(|(_, _, conds)| 0x4C + conds.len())
            .sum();
        let container_len = 0x30 + trans_bytes + RECORD_BYTES;
        cursor += container_len + CLIP_LEAF_BYTES;
    }

    // Emit node stream with exact relative pointers.
    let mut stream = Vec::with_capacity(cursor);

    // Root StateMachine (type 1)
    put_u16(&mut stream, 1);
    put_u16(&mut stream, 0);
    put_u32(&mut stream, joaat32("StateMachine"));
    put_u32(&mut stream, (sm_len - 8) as u32);
    put_u32(&mut stream, 0); // +0x0C
    put_u32(&mut stream, (child_cnt as u32) << 16); // +0x10
    stream.extend_from_slice(&[0u8; 0x10]); // +0x14..+0x24
    put_u32(&mut stream, (0x34 + child_cnt * 8) as u32); // +0x24
    stream.extend_from_slice(&[0u8; 0x1C]); // +0x28..+0x44
    put_u32(&mut stream, 0x3F80_0000); // +0x44 = 1.0f
    stream.extend_from_slice(&[0u8; 0x0C]); // +0x48..+0x54
    put_u32(&mut stream, (4 + child_cnt * 8) as u32); // +0x54
    for (idx, state) in ordered.iter().enumerate() {
        let shash = name_or_hex_hash(&state.id);
        put_u32(&mut stream, shash);
        let rel_pos = stream.len() as isize;
        let rel = (state_offsets[idx] as isize - rel_pos) as i32;
        put_i32(&mut stream, rel);
    }
    debug_assert_eq!(stream.len(), sm_len);

    // Each State (type 0x16) + Clip leaf (type 0x0B)
    for (idx, state) in ordered.iter().enumerate() {
        debug_assert_eq!(stream.len(), state_offsets[idx]);
        let shash = name_or_hex_hash(&state.id);
        let clip_name = if state.clip.trim().is_empty() {
            state.id.as_str()
        } else {
            state.clip.as_str()
        };
        let clip_hash = name_or_hex_hash(clip_name);
        let trans_list = &outgoing[idx];
        let trans_bytes: usize = trans_list.iter().map(|(_, _, c)| 0x4C + c.len()).sum();
        let container_len = 0x30 + trans_bytes + RECORD_BYTES;

        put_u16(&mut stream, 0x16);
        put_u16(&mut stream, idx as u16);
        put_u32(&mut stream, shash);
        put_u32(&mut stream, (container_len - 8) as u32);
        put_u32(&mut stream, 1); // +0x0C flags32
        put_u32(&mut stream, ((trans_list.len() as u32) << 24) | (1u32 << 16)); // +0x10
        stream.extend_from_slice(&[0u8; 0x10]); // +0x14..+0x24
        put_u32(&mut stream, 0x0C); // +0x24 trans rel
        put_u32(&mut stream, (8 + trans_bytes) as u32); // +0x28 rec rel from +0x28
        put_u32(&mut stream, 1); // +0x2C rec_count = 1

        // Transitions
        for (to_idx, tr, conds) in trans_list {
            let tstart = stream.len();
            let tsize = 0x4C + conds.len();
            let blend = if tr.blend_time.is_finite() {
                tr.blend_time.clamp(0.0, 10.0)
            } else {
                0.25
            };
            let mut block = vec![0u8; 0x4C];
            block[0x00..0x04].copy_from_slice(&0x5541_404Au32.to_le_bytes());
            block[0x0C..0x10].copy_from_slice(&joaat32(&format!("{}_{}", state.id, ordered[*to_idx].id)).to_le_bytes());
            block[0x10..0x14].copy_from_slice(&(tsize as u32).to_le_bytes());
            block[0x14..0x18].copy_from_slice(&0xADD2_3FFFu32.to_le_bytes());
            block[0x1C..0x20].copy_from_slice(&blend.to_bits().to_le_bytes());
            block[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
            block[0x34..0x38].copy_from_slice(&1u32.to_le_bytes());
            block[0x3C..0x40].copy_from_slice(&1u32.to_le_bytes());
            let tgt_pos = (tstart + 0x48) as isize;
            let rel = (state_offsets[*to_idx] as isize - tgt_pos) as i32;
            block[0x48..0x4C].copy_from_slice(&rel.to_le_bytes());
            stream.extend_from_slice(&block);
            stream.extend_from_slice(conds);
        }

        // Modal 28-byte state record
        put_u32(&mut stream, RECORD_BYTES as u32);
        put_u32(&mut stream, 0x0100_0000);
        put_u32(&mut stream, 0);
        put_u32(&mut stream, shash);
        put_u32(&mut stream, 0);
        put_u32(&mut stream, 0);
        put_u32(&mut stream, 0);

        // Clip leaf node (type 0x0B, 32 bytes)
        put_u16(&mut stream, 0x0B);
        put_u16(&mut stream, 0);
        put_u32(&mut stream, clip_hash);
        put_u32(&mut stream, 0x0000_5556);
        put_u32(&mut stream, shash);
        put_u32(&mut stream, 0);
        put_u32(&mut stream, 0x3F80_0000);
        put_u32(&mut stream, 0);
        put_u32(&mut stream, 0);
    }

    // Wrap with 32-byte MoVE v19 header + signal tables.
    let size_a = (12 + (arr_a.len() + arr_b.len()) * 4 + stream.len()) as i32;
    let mut out = Vec::with_capacity(0x20 + 32 + arr_a.len() * 4 + arr_b.len() * 4 + defs.len() * 5 + stream.len());
    out.extend_from_slice(b"MoVE");
    put_u32(&mut out, 19);
    put_u32(&mut out, 0);
    put_u32(&mut out, 0);
    put_u32(&mut out, 0);
    put_u32(&mut out, name_or_hex_hash(graph_name));
    put_i32(&mut out, size_a);
    put_i32(&mut out, 0); // sizeB = 0
    put_u32(&mut out, arr_a.len() as u32);
    for h in &arr_a {
        put_u32(&mut out, *h);
    }
    put_u32(&mut out, arr_b.len() as u32);
    for h in &arr_b {
        put_u32(&mut out, *h);
    }
    put_u32(&mut out, 0); // field34
    put_u32(&mut out, defs.len() as u32);
    for (h, kind) in &defs {
        put_u32(&mut out, *h);
        out.push(*kind);
    }
    out.extend_from_slice(&[0u8; 10]); // flag41, flag40, word38, word3c
    out.extend_from_slice(&stream);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect_mrf_details;

    #[test]
    fn compiled_mrf_round_trips_states_signals_blend_and_conditions() {
        let spec = MrfCompileSpec {
            name: "custom_wave_net".into(),
            default_state: "Idle".into(),
            signals: vec![
                MrfCompileSignal {
                    name: "Wave".into(),
                    kind: "event".into(),
                },
                MrfCompileSignal {
                    name: "Active".into(),
                    kind: "bool".into(),
                },
                MrfCompileSignal {
                    name: "Speed".into(),
                    kind: "float".into(),
                },
            ],
            states: vec![
                MrfCompileState {
                    id: "Idle".into(),
                    clip: "static_pose".into(),
                },
                MrfCompileState {
                    id: "Wave".into(),
                    clip: "wave_test".into(),
                },
            ],
            transitions: vec![
                MrfCompileTransition {
                    from: "Idle".into(),
                    to: "Wave".into(),
                    event: "Wave".into(),
                    guards: vec![MrfCompileGuard {
                        signal: "Active".into(),
                        op: "==".into(),
                        bool_val: Some(true),
                        num_val: None,
                    }],
                    blend_time: 0.25,
                    exit_time: None,
                },
                MrfCompileTransition {
                    from: "Wave".into(),
                    to: "Idle".into(),
                    event: String::new(),
                    guards: vec![MrfCompileGuard {
                        signal: "Speed".into(),
                        op: "<".into(),
                        bool_val: None,
                        num_val: Some(0.15),
                    }],
                    blend_time: 0.2,
                    exit_time: Some(0.95),
                },
            ],
        };
        let bytes = compile_mrf_graph(&spec).unwrap();
        let det = inspect_mrf_details(&bytes, "custom_wave_net.mrf").unwrap();
        assert_eq!(det.name_hash, joaat32("custom_wave_net"));
        assert_eq!(det.machines.len(), 1);
        assert_eq!(det.machines[0].states.len(), 2);
        assert_eq!(det.machines[0].initial_state, joaat32("Idle"));
        assert_eq!(det.requests, vec![joaat32("Wave")]);
        assert_eq!(det.flags, vec![joaat32("Active")]);
        assert_eq!(det.transitions.len(), 2);
        assert!((det.transitions[0].blend_time - 0.25).abs() < 1e-5);
        assert_eq!(det.transitions[0].conditions.len(), 2);
        assert_eq!(det.transitions[1].conditions.len(), 2);
        assert_eq!(det.transitions[1].conditions[1].kind_id, 12);
    }
}
