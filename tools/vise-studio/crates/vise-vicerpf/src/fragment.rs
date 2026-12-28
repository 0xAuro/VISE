//! Fragments (type 3, `.zft`): the pieces a prop, a vehicle or a ped is made of. Each piece has a bone, a weight, what
//! it takes to break it off and how far it turns or slides. The layout is in docs/FORMAT.md, "Type 3 (zft): the pieces".
//! The drawables of the same file are src/model.rs. `edits` and `apply` put the numbers of an edited JSON back in place.

use crate::jointlimit::{self, Limit};
use crate::world::R;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;

pub struct Fragment {
    pub name: String,
    /// The weight of all its pieces, in kg by the look of it. None when it has no pieces, only drawables.
    pub mass: Option<f32>,
    pub bones: Vec<Bone>,
    /// It has a second model for when it is damaged.
    pub damaged: bool,
    pub groups: Vec<Group>,
    /// Ties between two groups that need not be parent and child.
    pub links: Vec<[u16; 2]>,
    /// Shapes of their own on a bone. They are not pieces.
    pub shapes: Vec<BoneShape>,
}

pub struct Bone {
    pub name: String,
    hash: u32,
    /// Which axes it may turn round (the low 3 bits) and slide along (bits 4 to 6).
    free: u32,
}

/// What comes off in one piece.
pub struct Group {
    at: usize,
    pub bone: usize,
    pub parent: Option<usize>,
    /// What it takes to break it off. None when it never does.
    pub strength: Option<f32>,
    /// The share of a force that goes on to its parent, and from the parent to it.
    pub pass: [f32; 2],
    pub health: f32,
    /// Damage below this does nothing.
    pub least_damage: f32,
    /// The number of its glass pane.
    pub pane: Option<u16>,
    pub joint: Joint,
    pub parts: Vec<Part>,
}

/// How a group moves on its parent. With none of them it is fixed until it breaks off.
#[derive(Default)]
pub struct Joint {
    pub turn: Option<Range>,
    pub slide: Option<Range>,
    pub swing: Option<Limit>,
}

/// The least and the most on X, Y and Z, and the axes that are free.
pub struct Range {
    at: usize,
    pub axes: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub struct Part {
    /// 0 for a normal part. A part of state 1 is not in the whole object and its weight does not count.
    pub state: u8,
    pub mass: f32,
    pub rotation: [f32; 4],
    pub position: [f32; 3],
    pub shape: Shape,
    /// The columns and rows of a vehicle's window.
    pub window: Option<[u16; 2]>,
}

pub struct Shape {
    pub kind: u8,
    pub radius: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub struct BoneShape {
    pub bone: usize,
    pub rotation: [f32; 4],
    pub position: [f32; 3],
    pub shape: Shape,
}

fn quat(r: &R, o: usize) -> Result<[f32; 4]> {
    Ok([r.f32(o)?, r.f32(o + 4)?, r.f32(o + 8)?, r.f32(o + 12)?])
}

fn half(r: &R, o: usize) -> Result<f32> {
    Ok(half::f16::from_bits(r.u16(o)?).to_f32())
}

fn text(r: &R, o: usize) -> Result<String> {
    let b = r.d.get(o..).context("a name past the end")?;
    let n = b.iter().take(256).position(|&c| c == 0).context("a name of more than 255 bytes")?;
    Ok(std::str::from_utf8(&b[..n]).context("a name that is not text")?.to_string())
}

/// The `n` elements of `size` bytes that the pointer at `o` leads to. They are all there.
fn array(r: &R, o: usize, n: usize, size: usize, what: &str) -> Result<usize> {
    if n == 0 {
        return Ok(0);
    }
    let at = r.ptr(o)?.with_context(|| format!("{n} {what} that point nowhere"))?;
    r.bytes(at, n * size).with_context(|| format!("its {n} {what}"))?;
    Ok(at)
}

fn shape(r: &R, o: usize) -> Result<Shape> {
    let at = r.ptr(o)?.context("a part with no shape")?;
    Ok(Shape { kind: r.u8(at + 0x10)?, radius: r.f32(at + 0x14)?, min: r.f3(at + 0x30)?, max: r.f3(at + 0x20)? })
}

/// The bones of the first drawable, at `d`.
fn bones(r: &R, d: usize) -> Result<Vec<Bone>> {
    let Some(s) = r.ptr(d + 0x18)? else { return Ok(Vec::new()) };
    let n = r.u16(s + 0x6C)? as usize;
    let at = array(r, s + 0x28, n, 0x50, "bones")?;
    (at..at + 0x50 * n).step_by(0x50).map(|b| {
        let name = r.ptr(b + 0x30)?.context("a bone with no name")?;
        Ok(Bone { name: text(r, name)?, hash: r.u32(b + 0x1C)?, free: r.u32(b + 0x40)? })
    }).collect()
}

/// The joints of the drawable at `d`, by the hash of their bone.
fn joints(r: &R, d: usize, bones: &[Bone]) -> Result<HashMap<u32, Joint>> {
    let mut out: HashMap<u32, Joint> = HashMap::new();
    let Some(j) = r.ptr(d + 0x90)? else { return Ok(out) };
    let free: HashMap<u32, u32> = bones.iter().map(|b| (b.hash, b.free)).collect();
    let (n, size) = (r.u32(j + 0x1C)? as usize, 0x90);
    let first = array(r, j + 0x20, n, size, "ball joints")?;
    for i in 0..n {
        let l = jointlimit::limit(r.d, first + size * i).with_context(|| format!("ball joint {i}"))?;
        out.entry(l.bone).or_default().swing.get_or_insert(l);
    }
    for (o, first_axis, what) in [(0x2C, 0, "turn limits"), (0x3C, 4, "slide limits")] {
        let n = r.u32(j + o)? as usize;
        let at = array(r, j + o + 4, n, 0x30, what)?;
        for e in (0..n).map(|i| at + 0x30 * i) {
            let bone = r.u32(e + 0x20)?;
            let free = free.get(&bone).context("a joint of no bone")? >> first_axis;
            let axes = ['x', 'y', 'z'].into_iter().enumerate().filter(|(k, _)| free >> k & 1 != 0).map(|(_, c)| c).collect();
            let range = Range { at: e, axes, min: r.f3(e)?, max: r.f3(e + 0x10)? };
            let joint = out.entry(bone).or_default();
            if o == 0x2C { joint.turn.get_or_insert(range) } else { joint.slide.get_or_insert(range) };
        }
    }
    Ok(out)
}

/// The columns and rows of each window of a vehicle, by the number of its part.
fn windows(r: &R) -> Result<HashMap<u32, [u16; 2]>> {
    let Some(w) = r.ptr(0xF0)? else { return Ok(HashMap::new()) };
    ensure!(r.bytes(w, 4)? == b"HWGV", "its windows do not start with HWGV");
    (0..r.u16(w + 6)? as usize).map(|i| {
        let at = w + r.u32(w + 0x10 + 8 * i)? as usize;
        ensure!(r.bytes(at + 0x40, 4)? == b"CWGV", "window {i} has no CWGV");
        Ok((r.u32(w + 0xC + 8 * i)?, [r.u16(at + 0x48)?, r.u16(at + 0x4A)?]))
    }).collect()
}

pub fn read(d: &[u8], virt: usize) -> Result<Fragment> {
    let r = R { d, virt };
    let drawables = r.u16(0x30)? as usize;
    let first = array(&r, 0x18, drawables.max(1), 0x110, "drawables")?;
    let bones = bones(&r, first)?;
    let by_hash: HashMap<u32, usize> = bones.iter().enumerate().rev().map(|(i, b)| (b.hash, i)).collect();
    let named = |i: usize, name: &str| Ok::<_, anyhow::Error>(r.ptr(first + 0x110 * i + 0xC0)?.map(|n| text(&r, n)).transpose()?.is_some_and(|n| n == name));

    let (ng, np) = (r.i16(0x34)?.max(0) as usize, r.u16(0x36)? as usize);
    let mut joints = joints(&r, first, &bones)?;
    let windows = windows(&r)?;
    let (at, parts) = (array(&r, 0x20, ng, 0x70, "groups")?, array(&r, 0x28, np, 0x50, "parts")?);
    let (mut groups, mut next) = (Vec::with_capacity(ng), 0);
    for (i, g) in (0..ng).map(|i| (i, at + 0x70 * i)) {
        let bone = r.i16(g + 0x10)? as usize;
        ensure!(bones.get(bone).is_some_and(|b| b.hash == r.u32(g + 8).unwrap_or(!b.hash)), "group {i} is not on the bone it names");
        let parent = r.i16(g + 0x16)?;
        ensure!((parent as i64) < i as i64, "group {i} comes before its parent");
        let ends = [r.u16(g + 0x1A)?, r.u16(g + 0x1C)?, r.u16(g + 0x1E)?, r.u16(g + 0x20)?].map(usize::from);
        ensure!(ends[0] == next && ends.is_sorted() && ends[3] <= np, "group {i} has the parts {ends:?} of {np}, after {next}");
        next = ends[3];
        let parts = (ends[0]..ends[3]).map(|k| {
            let p = parts + 0x50 * k;
            ensure!(r.u16(p + 0x48)? as usize == i, "part {k} is of another group");
            Ok(Part {
                state: (k >= ends[1]) as u8 + (k >= ends[2]) as u8, mass: r.f32(p + 0x2C)?, rotation: quat(&r, p)?, position: r.f3(p + 0x10)?,
                shape: shape(&r, p + 0x30)?, window: windows.get(&(k as u32)).copied(),
            })
        }).collect::<Result<_>>().with_context(|| format!("group {i}"))?;
        let strength = half(&r, g + 0x28)?;
        groups.push(Group {
            at: g, bone, parent: usize::try_from(parent).ok(), strength: (strength >= 0.0).then_some(strength), pass: [half(&r, g + 0x2A)?, half(&r, g + 0x2C)?],
            health: half(&r, g + 0x32)?, least_damage: half(&r, g + 0x30)?, pane: if r.u32(g)? & 2 != 0 { Some(r.u16(g + 0x62)?) } else { None },
            joint: joints.remove(&bones[bone].hash).unwrap_or_default(), parts,
        });
    }
    ensure!(next == np, "{next} of its {np} parts are in a group");

    let (mut links, mut shapes) = (Vec::new(), Vec::new());
    if let Some(l) = r.ptr(0x50)? {
        let n = r.u16(l + 8)? as usize;
        let at = array(&r, l, n, 0x18, "links")?;
        for e in (0..n).map(|i| at + 0x18 * i) {
            let ends = [r.u16(e + 0x10)?, r.u16(e + 0x12)?];
            ensure!(ends.iter().all(|&g| (g as usize) < ng), "a link to no group");
            links.push(ends);
        }
    }
    if let Some(s) = r.ptr(0x38)? {
        let n = r.u16(s + 0x10)? as usize;
        let at = array(&r, s, n, 0x40, "shapes")?;
        for e in (0..n).map(|i| at + 0x40 * i) {
            let bone = *by_hash.get(&r.u32(e + 0x38)?).context("a shape on no bone")?;
            shapes.push(BoneShape { bone, rotation: quat(&r, e)?, position: r.f3(e + 0x10)?, shape: shape(&r, e + 0x20)? });
        }
    }
    let mass = match r.ptr(0x10)? {
        Some(p) => Some(r.f32(p + 0x4C)?),
        None => None,
    };
    let name = text(&r, r.ptr(0xA8)?.context("it has no name")?)?;
    Ok(Fragment { name, mass, damaged: drawables > 1 && named(1, "damaged")?, bones, groups, links, shapes })
}

/// `v` to four places; what is no number is null.
fn num(v: f32) -> String {
    if v.is_finite() { ((v as f64 * 1e4).round() / 1e4 + 0.0).to_string() } else { "null".into() }
}

fn list(v: &[f32]) -> String {
    format!("[{}]", v.iter().map(|&v| num(v)).collect::<Vec<_>>().join(", "))
}

/// Where something is: its position, and its rotation unless it has none.
fn place(position: &[f32; 3], rotation: &[f32; 4]) -> String {
    let turned = if *rotation == [0.0, 0.0, 0.0, 1.0] { String::new() } else { format!(", \"rotation\": {}", list(rotation)) };
    format!("\"position\": {}{turned}", list(position))
}

impl Shape {
    fn json(&self) -> String {
        let kind = match self.kind {
            0 => "\"sphere\"",
            3 => "\"box\"",
            5 => "\"mesh\"",
            6 => "\"several\"",
            k => &k.to_string(),
        };
        format!("\"shape\": {{\"kind\": {kind}, \"radius\": {}, \"min\": {}, \"max\": {}}}", num(self.radius), list(&self.min), list(&self.max))
    }
}

impl Joint {
    fn json(&self) -> String {
        let range = |r: &Range| format!("{{\"axes\": \"{}\", \"min\": {}, \"max\": {}}}", r.axes, list(&r.min), list(&r.max));
        let all = [("turn", self.turn.as_ref().map(range)), ("slide", self.slide.as_ref().map(range)), ("swing", self.swing.as_ref().map(|l| format!("{{{}}}", l.json())))];
        all.into_iter().filter_map(|(k, v)| v.map(|v| format!("\"{k}\": {v}"))).collect::<Vec<_>>().join(", ")
    }
}

/// `"name": [` and a line for each of `v`, or nothing when there are none.
fn lines(s: &mut String, name: &str, v: Vec<String>) {
    if !v.is_empty() {
        let _ = write!(s, ",\n  \"{name}\": [\n    {}\n  ]", v.join(",\n    "));
    }
}

/// What a fragment has besides its drawables as JSON. A group names its parent by its number in the list, from 0.
pub fn to_json(f: &Fragment) -> String {
    let q = |s: &str| Value::from(s).to_string();
    let bone = |i: usize| q(&f.bones[i].name);
    let mut s = format!("{{\n  \"name\": {}", q(&f.name));
    if let Some(m) = f.mass {
        let _ = write!(s, ",\n  \"mass\": {}", num(m));
    }
    let _ = write!(s, ",\n  \"damaged_model\": {}", f.damaged);
    lines(&mut s, "groups", f.groups.iter().map(|g| {
        let mut l = format!("{{\"bone\": {}, \"parent\": {}, \"strength\": {}, ", bone(g.bone), g.parent.map_or("null".into(), |p| p.to_string()), g.strength.map_or("null".into(), num));
        let _ = write!(l, "\"pass_up\": {}, \"pass_down\": {}, \"health\": {}, \"least_damage\": {}", num(g.pass[0]), num(g.pass[1]), num(g.health), num(g.least_damage));
        if let Some(p) = g.pane {
            let _ = write!(l, ", \"pane\": {p}");
        }
        let _ = write!(l, ", \"joint\": {{{}}}, \"parts\": [", g.joint.json());
        for (i, p) in g.parts.iter().enumerate() {
            let _ = write!(l, "{}\n      {{", if i > 0 { "," } else { "" });
            if p.state > 0 {
                let _ = write!(l, "\"state\": {}, ", p.state);
            }
            let _ = write!(l, "\"mass\": {}, {}, {}", num(p.mass), place(&p.position, &p.rotation), p.shape.json());
            if let Some([x, y]) = p.window {
                let _ = write!(l, ", \"window\": [{x}, {y}]");
            }
            l.push('}');
        }
        l + if g.parts.is_empty() { "]}" } else { "\n    ]}" }
    }).collect());
    lines(&mut s, "links", f.links.iter().map(|l| format!("{l:?}")).collect());
    lines(&mut s, "bone_shapes", f.shapes.iter().map(|b| format!("{{\"bone\": {}, {}, {}}}", bone(b.bone), place(&b.position, &b.rotation), b.shape.json())).collect());
    s + "\n}\n"
}

/// A number of the JSON that is not the entry's own: what goes where.
pub struct Edit {
    at: usize,
    value: f32,
    to: To,
}

#[derive(PartialEq)]
enum To {
    /// A strength or a share: `weakest` is worked out again after it.
    Force,
    Half,
    Float,
}

/// Calls `f` with the path and the new value of each value that differs. The two have the same keys and lists.
fn differ(path: &str, old: &Value, new: &Value, f: &mut dyn FnMut(&str, &Value) -> Result<()>) -> Result<()> {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            if let Some(k) = b.keys().find(|k| !a.contains_key(*k)) {
                bail!("{path}/{k}: the entry has no such value, and nothing can be added");
            }
            a.iter().try_for_each(|(k, a)| differ(&format!("{path}/{k}"), a, b.get(k).with_context(|| format!("{path}/{k} is missing, and nothing can be taken out"))?, f))
        }
        (Value::Array(a), Value::Array(b)) => {
            ensure!(a.len() == b.len(), "{path} has {} items and the entry's has {}: nothing can be added or taken out", b.len(), a.len());
            a.iter().zip(b).enumerate().try_for_each(|(i, (a, b))| differ(&format!("{path}/{i}"), a, b, f))
        }
        // 250 and 250.0 are the same
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => Ok(()),
        _ if old == new => Ok(()),
        _ => f(path, new),
    }
}

/// What `text`, the JSON of the fragment `d` edited, changes in it.
pub fn edits(d: &[u8], virt: usize, text: &str) -> Result<Vec<Edit>> {
    let f = read(d, virt)?;
    let (old, new) = (serde_json::from_str(&to_json(&f))?, serde_json::from_str(text).context("it is not JSON")?);
    let mut out = Vec::new();
    differ("", &old, &new, &mut |path, v| {
        let number = || v.as_f64().map(|v| v as f32).filter(|v| v.is_finite()).with_context(|| format!("{path}: {v} is not a number that fits"));
        let keys: Vec<&str> = path.split('/').skip(1).collect();
        // `differ` only gives paths that the entry's own JSON has
        let group = |i: &str| Ok::<_, anyhow::Error>(&f.groups[i.parse::<usize>()?]);
        out.push(match keys[..] {
            ["groups", i, "strength"] if v.is_null() => Edit { at: group(i)?.at + 0x28, value: -1.0, to: To::Force },
            ["groups", i, key @ ("strength" | "pass_up" | "pass_down" | "least_damage" | "health")] => {
                let value = number()?;
                ensure!((0.0..=65504.0).contains(&value), "{path}: {value} is not from 0 to 65504{}", if key == "strength" { ". A group that never breaks off has null" } else { "" });
                let (o, to) = match key {
                    "strength" => (0x28, To::Force),
                    "pass_up" => (0x2A, To::Force),
                    "pass_down" => (0x2C, To::Force),
                    "least_damage" => (0x30, To::Half),
                    _ => (0x32, To::Half),
                };
                Edit { at: group(i)?.at + o, value, to }
            }
            ["groups", i, "joint", kind @ ("turn" | "slide"), end @ ("min" | "max"), k] => {
                let j = &group(i)?.joint;
                let range = if kind == "turn" { &j.turn } else { &j.slide }.as_ref().context("a joint without its range")?;
                Edit { at: range.at + if end == "max" { 0x10 } else { 0 } + 4 * k.parse::<usize>()?, value: number()?, to: To::Float }
            }
            _ => bail!("{path} cannot be changed. In a group you can change strength, pass_up, pass_down, health, least_damage, and the min and max of a turn or a slide"),
        });
        Ok(())
    })?;
    Ok(out)
}

/// The fragment `d` with `edits` in place.
pub fn apply(d: &[u8], virt: usize, edits: &[Edit]) -> Result<Vec<u8>> {
    let mut out = d.to_vec();
    for e in edits {
        let half = half::f16::from_f32(e.value).to_le_bytes();
        let b: &[u8] = if e.to == To::Float { &e.value.to_le_bytes() } else { &half };
        out.get_mut(e.at..e.at + b.len()).context("a value past the end")?.copy_from_slice(b);
    }
    for (i, g) in read(&out, virt)?.groups.iter().enumerate() {
        for r in [&g.joint.turn, &g.joint.slide].into_iter().flatten().filter(|r| edits.iter().any(|e| (r.at..r.at + 0x1C).contains(&e.at))) {
            // a few of the game's own are over by a last bit
            ensure!((0..3).all(|k| r.min[k] <= r.max[k] + 1e-6), "group {i}: a min of its joint is over the max");
        }
    }
    if edits.iter().any(|e| e.to == To::Force) {
        weakest(&mut out, virt)?;
    }
    Ok(out)
}

/// Works out again, for each group, the least force on it that breaks something, and the group that breaks. The same
/// sum as the game's own (0x145168770), which gives what is in the file for all 183,003 groups of the game.
fn weakest(d: &mut [u8], virt: usize) -> Result<()> {
    let r = R { d, virt };
    let (roots, n) = (r.u16(0x32)? as i32, r.i16(0x34)?.max(0) as usize);
    let at = array(&r, 0x20, n, 0x70, "groups")?;
    let all = |o: usize| (0..n).map(|i| half(&r, at + 0x70 * i + o)).collect::<Result<Vec<f32>>>();
    let (strength, up, down) = (all(0x28)?, all(0x2A)?, all(0x2C)?);
    let parent = (0..n).map(|i| Ok(r.i16(at + 0x70 * i + 0x16)? as i32)).collect::<Result<Vec<i32>>>()?;
    ensure!(parent.iter().enumerate().all(|(i, &p)| p < i as i32), "a group comes before its parent");
    // whether `g` is `over` or below it. The game does not go on to the first group after the roots, or to a root
    let below = |mut g: i32, over: i32| loop {
        if g == over {
            return true;
        }
        g = parent[g as usize];
        if g <= roots {
            return false;
        }
    };
    let found: Vec<(f32, u16)> = (0..n).map(|i| {
        let own = strength[i];
        let mut best = (own, i as u16);
        'others: for (j, &s) in strength.iter().enumerate().filter(|&(j, &s)| j != i && s >= 0.0) {
            // the group that both hang on
            let mut both = i as i32;
            while both >= roots && !below(j as i32, both) {
                both = parent[both as usize];
            }
            if both < 0 || !below(j as i32, both) {
                continue;
            }
            // what is left of a force of `own` on the way up to it, and then down to the other
            let mut left = own;
            if !(0.0..=s).contains(&own) {
                let mut g = i as i32;
                while g > both {
                    left *= up[g as usize];
                    if left >= 0.0 && s >= left {
                        break;
                    }
                    g = parent[g as usize];
                }
            }
            let breaks = |left: f32| left < 0.0 || s < left;
            if !breaks(left) {
                continue;
            }
            let mut g = j as i32;
            while g > both {
                left *= down[g as usize];
                if !breaks(left) {
                    continue 'others;
                }
                g = parent[g as usize];
            }
            let force = s * own / left;
            if best.0 < 0.0 || force < best.0 {
                best = (force, j as u16);
            }
        }
        best
    }).collect();
    for (i, (force, group)) in found.into_iter().enumerate() {
        let force = force.clamp(-65504.0, 65504.0);
        let mut h = half::f16::from_f32(force);
        // the game rounds toward 0
        if h.to_f32().abs() > force.abs() {
            h = half::f16::from_bits(h.to_bits() - 1);
        }
        let g = at + 0x70 * i;
        d[g + 0x66..g + 0x68].copy_from_slice(&h.to_le_bytes());
        d[g + 0x68..g + 0x6A].copy_from_slice(&group.to_le_bytes());
    }
    Ok(())
}

