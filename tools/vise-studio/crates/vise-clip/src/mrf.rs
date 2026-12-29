//! Raw MoVE v19 `.mrf` reader. RSC8 wrappers are rejected.
//!
//! Header, signal table, and the state-machine / container anchors match
//! `scripts/stream-anim/mrf_v19.py`. Signal names are the hashes from the
//! definition table. State nodes are the containers that follow a machine.

use vise_studio_api::{MrfEdge, MrfGraph, MrfNode, StudioError, StudioResult};

const MAGIC: &[u8; 4] = b"MoVE";
const VERSION: u32 = 19;

/// Inspect a raw MoVE v19 network into state nodes, signal nodes, and edges.
pub fn inspect_mrf(bytes: &[u8], name: &str) -> StudioResult<MrfGraph> {
    Ok(inspect_mrf_details(bytes, name)?.graph)
}

/// Additional binary facts for editors without changing the frozen graph DTO.
pub struct MrfInspectDetails {
    pub graph: MrfGraph,
    pub name_hash: u32,
    pub node_count: usize,
    pub signals: Vec<(u32, u8)>,
    pub machines: Vec<MrfMachineInspect>,
}

pub struct MrfMachineInspect {
    pub initial_state: u32,
    pub states: Vec<u32>,
    pub transition_words: Vec<u32>,
}

pub fn inspect_mrf_details(bytes: &[u8], name: &str) -> StudioResult<MrfInspectDetails> {
    if bytes.len() >= 4 && &bytes[..4] == b"RSC8" {
        return Err(StudioError::invalid_format(
            "file is RSC8; MoVE networks are raw",
        ));
    }
    if bytes.len() < 0x20 {
        return Err(StudioError::invalid_format("MoVE header is truncated"));
    }
    if &bytes[..4] != MAGIC {
        return Err(StudioError::invalid_format("MoVE magic mismatch"));
    }
    let version = u32(bytes, 4).ok_or_else(|| StudioError::invalid_format("truncated version"))?;
    if version != VERSION {
        return Err(StudioError::invalid_format(format!(
            "version {version} is not {VERSION}"
        )));
    }
    let size_a = i32(bytes, 0x18).ok_or_else(|| StudioError::invalid_format("truncated sizeA"))?;
    let size_b = i32(bytes, 0x1C).ok_or_else(|| StudioError::invalid_format("truncated sizeB"))?;
    let mut o = 0x20usize;
    let count_a = take_u32(bytes, &mut o, "countA")?;
    if count_a > 1_000_000 {
        return Err(StudioError::invalid_format(format!(
            "countA {count_a} is not plausible"
        )));
    }
    skip(bytes, &mut o, count_a as usize * 4, "arrA")?;
    let count_b = take_u32(bytes, &mut o, "countB")?;
    if count_b > 1_000_000 {
        return Err(StudioError::invalid_format(format!(
            "countB {count_b} is not plausible"
        )));
    }
    skip(bytes, &mut o, count_b as usize * 4, "arrB")?;
    let _field34 = take_u32(bytes, &mut o, "field34")?;
    let count_c = take_u32(bytes, &mut o, "countC")?;
    if count_c > 1_000_000 {
        return Err(StudioError::invalid_format(format!(
            "countC {count_c} is not plausible"
        )));
    }
    let mut signals = Vec::with_capacity(count_c as usize);
    let mut raw_signals = Vec::with_capacity(count_c as usize);
    for _ in 0..count_c {
        let hash = take_u32(bytes, &mut o, "signal hash")?;
        let kind = take_u8(bytes, &mut o, "signal type")?;
        signals.push((hash, signal_kind(kind)));
        raw_signals.push((hash, kind));
    }
    skip(bytes, &mut o, 1 + 1 + 4 + 4, "flags")?;
    let heap = (count_a as usize + count_b as usize) * 4;
    if size_a < 0 || size_b < 0 {
        return Err(StudioError::invalid_format("sizeA / sizeB are negative"));
    }
    let node_bytes = size_a as usize;
    let tables = 12 + heap;
    if node_bytes < tables {
        return Err(StudioError::invalid_format(
            "sizeA does not cover the count tables",
        ));
    }
    let node_len = node_bytes - tables;
    let tail = size_b as usize;
    if o + node_len + tail > bytes.len() {
        return Err(StudioError::invalid_format("truncated node stream"));
    }
    if o + node_len + tail != bytes.len() {
        return Err(StudioError::invalid_format(
            "leftover bytes after the network",
        ));
    }
    let stream = &bytes[o..o + node_len];
    let parsed = parse_stream(stream);
    let mut machines = Vec::new();
    for (i, node) in parsed.iter().enumerate() {
        if node.kind != "statemachine" {
            continue;
        }
        let states: Vec<u32> = parsed[i + 1..]
            .iter()
            .take_while(|n| n.kind == "container")
            .take(node.child_count as usize)
            .map(|n| n.hash)
            .collect();
        let initial_state = if states.contains(&node.initial) {
            node.initial
        } else {
            states.first().copied().unwrap_or(0)
        };
        machines.push(MrfMachineInspect {
            initial_state,
            states,
            transition_words: node.transition_words.clone(),
        });
    }
    Ok(MrfInspectDetails {
        graph: graph_from(name, &signals, &parsed),
        name_hash: u32(bytes, 0x14).unwrap_or(0),
        node_count: parsed.len(),
        signals: raw_signals,
        machines,
    })
}

struct Parsed {
    kind: &'static str,
    hash: u32,
    child_count: u32,
    initial: u32,
    transition_words: Vec<u32>,
}

fn graph_from(name: &str, signals: &[(u32, &'static str)], nodes: &[Parsed]) -> MrfGraph {
    let mut out_nodes = Vec::new();
    for (hash, kind) in signals {
        let id = hex_id(*hash);
        out_nodes.push(MrfNode {
            id: id.clone(),
            kind: (*kind).to_string(),
            label: id,
        });
    }
    let signal_set: Vec<u32> = signals.iter().map(|(h, _)| *h).collect();
    let mut edges = Vec::new();
    let mut i = 0;
    while i < nodes.len() {
        if nodes[i].kind == "statemachine" {
            let sm = &nodes[i];
            let sm_id = format!("sm_{}", hex_id(sm.hash));
            out_nodes.push(MrfNode {
                id: sm_id,
                kind: "statemachine".to_string(),
                label: hex_id(sm.hash),
            });
            let mut states = Vec::new();
            let mut j = i + 1;
            while j < nodes.len()
                && nodes[j].kind == "container"
                && states.len() < sm.child_count as usize
            {
                let id = hex_id(nodes[j].hash);
                out_nodes.push(MrfNode {
                    id: id.clone(),
                    kind: "state".to_string(),
                    label: id.clone(),
                });
                states.push(nodes[j].hash);
                j += 1;
            }
            let initial = if states.contains(&sm.initial) {
                sm.initial
            } else {
                states.first().copied().unwrap_or(0)
            };
            for word in &sm.transition_words {
                if *word == initial || !states.contains(word) {
                    continue;
                }
                let trigger = sm
                    .transition_words
                    .iter()
                    .find(|w| signal_set.contains(w))
                    .copied();
                edges.push(MrfEdge {
                    from: hex_id(initial),
                    to: hex_id(*word),
                    label: trigger.map(hex_id),
                });
            }
            edges.dedup_by(|a, b| a.from == b.from && a.to == b.to && a.label == b.label);
            i = j;
            continue;
        }
        if nodes[i].kind == "container" {
            let id = hex_id(nodes[i].hash);
            out_nodes.push(MrfNode {
                id: id.clone(),
                kind: "state".to_string(),
                label: id,
            });
        }
        i += 1;
    }
    MrfGraph {
        name: name.to_string(),
        nodes: out_nodes,
        edges,
    }
}

fn parse_stream(buf: &[u8]) -> Vec<Parsed> {
    let mut nodes = Vec::new();
    let mut off = 0usize;
    while off < buf.len() {
        if is_statemachine(buf, off) {
            let size = u32(buf, off + 8).unwrap_or(0) as usize;
            let end = off + 8 + size;
            if end > buf.len() {
                break;
            }
            nodes.push(parse_sm(&buf[off..end]));
            off = end;
            continue;
        }
        if is_container(buf, off) {
            let size = u32(buf, off + 8).unwrap_or(0) as usize;
            let end = off + 8 + size;
            if end > buf.len() {
                break;
            }
            nodes.push(parse_container(&buf[off..end]));
            off = end;
            continue;
        }
        let next = next_anchor(buf, off);
        if next <= off {
            break;
        }
        off = next;
    }
    nodes
}

fn parse_sm(blob: &[u8]) -> Parsed {
    let count = u32(blob, 0x10).unwrap_or(0) >> 16;
    let words = if blob.len() > 0x60 {
        words_of(&blob[0x60..])
    } else {
        Vec::new()
    };
    Parsed {
        kind: "statemachine",
        hash: u32(blob, 4).unwrap_or(0),
        child_count: count,
        initial: u32(blob, 0x58).unwrap_or(0),
        transition_words: words,
    }
}

fn parse_container(blob: &[u8]) -> Parsed {
    Parsed {
        kind: "container",
        hash: u32(blob, 4).unwrap_or(0),
        child_count: u32(blob, 0x2C).unwrap_or(0),
        initial: 0,
        transition_words: Vec::new(),
    }
}

fn is_statemachine(buf: &[u8], off: usize) -> bool {
    if off + 0x60 > buf.len() || u16(buf, off) != Some(1) || u16(buf, off + 2).unwrap_or(99) > 32 {
        return false;
    }
    let count = u32(buf, off + 0x10).unwrap_or(0) >> 16;
    if count > 4096 {
        return false;
    }
    if u32(buf, off + 0x24) != Some(0x34 + count * 8) {
        return false;
    }
    if u32(buf, off + 0x54) != Some(4 + count * 8) {
        return false;
    }
    if u32(buf, off + 0x44) != Some(0x3F80_0000) {
        return false;
    }
    for pos in [
        0x0C, 0x14, 0x18, 0x1C, 0x20, 0x28, 0x2C, 0x30, 0x34, 0x38, 0x3C, 0x40, 0x48, 0x4C,
    ] {
        if u32(buf, off + pos) != Some(0) {
            return false;
        }
    }
    let size = u32(buf, off + 8).unwrap_or(0) as usize;
    size >= 0x58 && off + 8 + size <= buf.len()
}

fn is_container(buf: &[u8], off: usize) -> bool {
    if off + 0x30 > buf.len() || u16(buf, off) != Some(0x16) || u16(buf, off + 2).unwrap_or(99) > 32
    {
        return false;
    }
    if u32(buf, off + 0x24) != Some(0x0C) || u32(buf, off + 0x28) != Some(8) {
        return false;
    }
    let size = u32(buf, off + 8).unwrap_or(0) as usize;
    let end = off + 8 + size;
    if size < 0x28 || end > buf.len() {
        return false;
    }
    let count = u32(buf, off + 0x2C).unwrap_or(u32::MAX);
    if count > 100_000 {
        return false;
    }
    let mut cursor = off + 0x30;
    for _ in 0..count {
        if cursor + 4 > end {
            return false;
        }
        let rec = u32(buf, cursor).unwrap_or(0) as usize;
        if rec < 4 || cursor + rec > end {
            return false;
        }
        cursor += rec;
    }
    true
}

fn next_anchor(buf: &[u8], off: usize) -> usize {
    let mut cursor = off + 4;
    while cursor + 12 <= buf.len() {
        if is_statemachine(buf, cursor) || is_container(buf, cursor) {
            return cursor;
        }
        cursor += 4;
    }
    buf.len()
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn signal_kind(type_id: u8) -> &'static str {
    match type_id {
        1 => "bool",
        2 => "float",
        3 => "int",
        4 => "hash",
        7 => "request",
        _ => "signal",
    }
}

fn hex_id(value: u32) -> String {
    format!("{value:08x}")
}

fn take_u32(buf: &[u8], o: &mut usize, what: &str) -> StudioResult<u32> {
    let v = u32(buf, *o).ok_or_else(|| StudioError::invalid_format(format!("truncated {what}")))?;
    *o += 4;
    Ok(v)
}

fn take_u8(buf: &[u8], o: &mut usize, what: &str) -> StudioResult<u8> {
    let v = *buf
        .get(*o)
        .ok_or_else(|| StudioError::invalid_format(format!("truncated {what}")))?;
    *o += 1;
    Ok(v)
}

fn skip(buf: &[u8], o: &mut usize, n: usize, what: &str) -> StudioResult<()> {
    if o.saturating_add(n) > buf.len() {
        return Err(StudioError::invalid_format(format!("truncated {what}")));
    }
    *o += n;
    Ok(())
}

fn u16(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn u32(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

fn i32(buf: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn container(name: u32) -> Vec<u8> {
        let mut body = Vec::new();
        put_u32(&mut body, 0);
        put_u32(&mut body, 0);
        put_u32(&mut body, 0);
        put_u32(&mut body, 0);
        put_u32(&mut body, 0);
        put_u32(&mut body, 0);
        put_u32(&mut body, 0x0C);
        put_u32(&mut body, 8);
        put_u32(&mut body, 0);
        let size = (4 + body.len()) as u32;
        let mut out = Vec::new();
        put_u16(&mut out, 0x16);
        put_u16(&mut out, 0);
        put_u32(&mut out, name);
        put_u32(&mut out, size);
        out.extend_from_slice(&body);
        out
    }

    fn statemachine(name: u32, initial: u32, child_count: u32, extra: &[u32]) -> Vec<u8> {
        let mut payload = Vec::new();
        put_u32(&mut payload, 0);
        put_u32(&mut payload, 0);
        put_u32(&mut payload, child_count << 16);
        payload.extend_from_slice(&[0u8; 16]);
        put_u32(&mut payload, 0x34 + child_count * 8);
        payload.extend_from_slice(&[0u8; 28]);
        put_u32(&mut payload, 0x3F80_0000);
        payload.extend_from_slice(&[0u8; 8]);
        put_u32(&mut payload, 0);
        put_u32(&mut payload, 4 + child_count * 8);
        put_u32(&mut payload, initial);
        put_u32(&mut payload, 0);
        for word in extra {
            put_u32(&mut payload, *word);
        }
        let size = payload.len() as u32;
        payload[..4].copy_from_slice(&size.to_le_bytes());
        let mut out = Vec::new();
        put_u16(&mut out, 1);
        put_u16(&mut out, 0);
        put_u32(&mut out, name);
        out.extend_from_slice(&payload);
        out
    }

    fn synthetic() -> Vec<u8> {
        let request = 0x1111_1111u32;
        let idle = 0x2222_2222u32;
        let wave = 0x3333_3333u32;
        let nodes = {
            let mut n = statemachine(0xABCD, idle, 2, &[wave, 0x8C, request]);
            n.extend(container(idle));
            n.extend(container(wave));
            n
        };
        let size_a = 12 + 4 + nodes.len() as i32;
        let mut out = Vec::new();
        out.extend_from_slice(b"MoVE");
        put_u32(&mut out, 19);
        put_u32(&mut out, 0);
        put_u32(&mut out, 0);
        put_u32(&mut out, 0);
        put_u32(&mut out, 0x5151);
        out.extend_from_slice(&size_a.to_le_bytes());
        put_u32(&mut out, 0);
        put_u32(&mut out, 1);
        put_u32(&mut out, request);
        put_u32(&mut out, 0);
        put_u32(&mut out, 0);
        put_u32(&mut out, 1);
        put_u32(&mut out, request);
        out.push(7);
        out.push(0);
        out.push(0);
        put_u32(&mut out, 0);
        put_u32(&mut out, 0);
        out.extend_from_slice(&nodes);
        out
    }

    #[test]
    fn extracts_signal_states_and_edge() {
        let graph = inspect_mrf(&synthetic(), "vise_anim_smoke").unwrap();
        assert_eq!(graph.name, "vise_anim_smoke");
        assert!(graph
            .nodes
            .iter()
            .any(|n| n.kind == "request" && n.id == "11111111"));
        assert!(graph
            .nodes
            .iter()
            .any(|n| n.kind == "state" && n.id == "22222222"));
        assert!(graph
            .nodes
            .iter()
            .any(|n| n.kind == "state" && n.id == "33333333"));
        assert!(graph.nodes.iter().any(|n| n.kind == "statemachine"));
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].from, "22222222");
        assert_eq!(graph.edges[0].to, "33333333");
        assert_eq!(graph.edges[0].label.as_deref(), Some("11111111"));
        let details = inspect_mrf_details(&synthetic(), "vise_anim_smoke").unwrap();
        assert_eq!(details.name_hash, 0x5151);
        assert_eq!(details.node_count, 3);
        assert_eq!(details.signals, vec![(0x1111_1111, 7)]);
        assert_eq!(details.machines.len(), 1);
        assert_eq!(details.machines[0].initial_state, 0x2222_2222);
        assert_eq!(details.machines[0].states, vec![0x2222_2222, 0x3333_3333]);
        assert_eq!(
            details.machines[0].transition_words,
            vec![0x3333_3333, 0x8C, 0x1111_1111]
        );
    }

    #[test]
    fn rejects_rsc8_and_bad_magic() {
        let err = inspect_mrf(b"RSC8\0\0\0\0", "x").unwrap_err();
        assert!(err.detail.contains("RSC8"));
        let err = inspect_mrf(&[0u8; 32], "x").unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidFormat);
    }
}
