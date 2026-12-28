//! Visual diff of two [`MetaNode`] trees into `vise.xml_patch.v1` ops.
//!
//! Paths are slash-separated. A repeated sibling tag becomes `Tag[index]`
//! (zero-based) unless a unique `name`, `handlingName`, or `type` attribute
//! can identify it (`Tag[handlingName=COQUETTE]`, `Tag[@type=WITNESS]`).

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

use vise_studio_api::{MetaNode, StudioResult, VpatchOpDto};

use crate::invalid;
use crate::psin::meta_tree_to_xml;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpatchDocument {
    pub mod_name: String,
    pub priority: i64,
    pub target: String,
    pub ops: Vec<VpatchOpDto>,
}

pub fn diff_meta_trees(base: &MetaNode, edited: &MetaNode) -> Vec<VpatchOpDto> {
    let mut ops = Vec::new();
    diff_node("", base, edited, &mut ops);
    ops
}

fn diff_node(path: &str, base: &MetaNode, edited: &MetaNode, mut ops: &mut Vec<VpatchOpDto>) {
    for (key, value) in &edited.attributes {
        match base.attributes.get(key) {
            Some(old) if old == value => {}
            _ => ops.push(set_attr(path_or_root(path, &edited.name), key, value)),
        }
    }
    for key in base.attributes.keys() {
        if !edited.attributes.contains_key(key) {
            ops.push(VpatchOpDto {
                op: "remove_node".into(),
                path: format!("{}/@{key}", path_or_root(path, &base.name)),
                payload: None,
            });
        }
    }
    let base_text = text_of(base);
    let edit_text = text_of(edited);
    if base_text != edit_text {
        if let Some(value) = edit_text {
            ops.push(VpatchOpDto {
                op: "set_text".into(),
                path: path_or_root(path, &edited.name),
                payload: Some(value),
            });
        }
    }

    let base_kids = element_children(base);
    let edit_kids = element_children(edited);
    let base_keys = keyed(&base_kids);
    let edit_keys = keyed(&edit_kids);

    for (key, _child) in &base_keys {
        if !edit_keys.contains_key(key) {
            ops.push(VpatchOpDto {
                op: "remove_node".into(),
                path: child_path(&path_or_root(path, &base.name), key),
                payload: None,
            });
        }
    }
    for (key, child) in &edit_keys {
        let child_p = child_path(&path_or_root(path, &edited.name), key);
        if let Some(old) = base_keys.get(key) {
            diff_node(&child_p, old, child, &mut ops);
        } else {
            ops.push(VpatchOpDto {
                op: "append_child".into(),
                path: path_or_root(path, &edited.name),
                payload: Some(fragment_xml(child)),
            });
        }
    }
}

fn path_or_root(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        parent.to_string()
    }
}

fn child_path(parent: &str, key: &str) -> String {
    if parent.is_empty() {
        key.to_string()
    } else {
        format!("{parent}/{key}")
    }
}

fn set_attr(path: String, attr: &str, value: &str) -> VpatchOpDto {
    VpatchOpDto {
        op: "set_attr".into(),
        path,
        payload: Some(json!({ "attr": attr, "value": value }).to_string()),
    }
}

fn text_of(node: &MetaNode) -> Option<String> {
    let parts: Vec<&str> = node
        .children
        .iter()
        .filter(|c| c.name == "#text")
        .filter_map(|c| c.attributes.get("value").map(String::as_str))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.concat())
    }
}

fn element_children(node: &MetaNode) -> Vec<&MetaNode> {
    node.children.iter().filter(|c| c.name != "#text").collect()
}

fn keyed<'a>(kids: &[&'a MetaNode]) -> BTreeMap<String, &'a MetaNode> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for kid in kids {
        *counts.entry(kid.name.as_str()).or_default() += 1;
    }
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for kid in kids {
        let idx = seen.entry(kid.name.as_str()).or_insert(0);
        let key = if *counts.get(kid.name.as_str()).unwrap_or(&0) == 1 && ident_attr(kid).is_none()
        {
            kid.name.clone()
        } else if let Some((attr, value)) = ident_attr(kid) {
            if attr == "type" {
                format!("{}[@type={value}]", kid.name)
            } else {
                format!("{}[{attr}={value}]", kid.name)
            }
        } else {
            format!("{}[{idx}]", kid.name)
        };
        *idx += 1;
        out.insert(key, *kid);
    }
    out
}

fn ident_attr(node: &MetaNode) -> Option<(&str, &str)> {
    for key in ["handlingName", "name", "type"] {
        if let Some(value) = node.attributes.get(key) {
            if !value.is_empty() && !value.contains([']', '/', '=']) {
                return Some((key, value));
            }
        }
    }
    None
}

fn fragment_xml(node: &MetaNode) -> String {
    let xml = meta_tree_to_xml(node);
    xml.lines()
        .skip(1)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub fn vpatch_to_json(doc: &VpatchDocument) -> StudioResult<String> {
    if doc.target.is_empty() || doc.mod_name.is_empty() {
        return Err(invalid("vpatch needs mod and target"));
    }
    let ops: Vec<Value> = doc.ops.iter().map(op_to_json).collect::<StudioResult<_>>()?;
    let body = PatchBody {
        schema: "vise.xml_patch.v1",
        mod_name: &doc.mod_name,
        priority: doc.priority,
        target: &doc.target,
        ops: &ops,
    };
    serde_json::to_string_pretty(&body).map_err(|e| invalid(e.to_string()))
}

fn op_to_json(op: &VpatchOpDto) -> StudioResult<Value> {
    match op.op.as_str() {
        "set_attr" => {
            let payload = op.payload.as_deref().unwrap_or("{}");
            let parsed: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
            let attr = parsed.get("attr").and_then(|v| v.as_str()).unwrap_or("value");
            let value = parsed
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or(payload);
            Ok(json!({ "op": "set_attr", "path": op.path, "attr": attr, "value": value }))
        }
        "set_text" => Ok(json!({
            "op": "set_text",
            "path": op.path,
            "value": op.payload.clone().unwrap_or_default()
        })),
        "append_child" => Ok(json!({
            "op": "append_child",
            "path": op.path,
            "xml": op.payload.clone().unwrap_or_default()
        })),
        "remove_node" => Ok(json!({ "op": "remove_node", "path": op.path })),
        "scale_attr" | "add_attr" | "bitset_set" | "bitset_clear" | "upsert_item" => {
            let extra: Value = serde_json::from_str(op.payload.as_deref().unwrap_or("{}"))
                .unwrap_or(Value::Null);
            let mut obj = json!({ "op": op.op, "path": op.path });
            if let (Some(map), Some(extra_map)) = (obj.as_object_mut(), extra.as_object()) {
                for (k, v) in extra_map {
                    map.insert(k.clone(), v.clone());
                }
            }
            Ok(obj)
        }
        other => Err(invalid(format!("unknown vpatch op {other}"))),
    }
}

#[derive(Serialize)]
struct PatchBody<'a> {
    schema: &'a str,
    #[serde(rename = "mod")]
    mod_name: &'a str,
    priority: i64,
    target: &'a str,
    ops: &'a [Value],
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(name: &str, attrs: &[(&str, &str)], children: Vec<MetaNode>) -> MetaNode {
        let mut attributes = BTreeMap::new();
        for (k, v) in attrs {
            attributes.insert((*k).to_string(), (*v).to_string());
        }
        MetaNode {
            name: name.into(),
            kind: "element".into(),
            attributes,
            children,
        }
    }

    fn text_el(name: &str, text: &str) -> MetaNode {
        el(
            name,
            &[],
            vec![MetaNode {
                name: "#text".into(),
                kind: "text".into(),
                attributes: BTreeMap::from([("value".into(), text.into())]),
                children: vec![],
            }],
        )
    }

    #[test]
    fn diff_emits_xml_patch_ops() {
        let base = el(
            "CHandlingDataMgr",
            &[],
            vec![el(
                "HandlingData",
                &[],
                vec![el(
                    "Item",
                    &[("handlingName", "COQUETTE")],
                    vec![text_el("fInitialDriveMaxFlatVel", "160")],
                )],
            )],
        );
        let edited = el(
            "CHandlingDataMgr",
            &[],
            vec![el(
                "HandlingData",
                &[],
                vec![el(
                    "Item",
                    &[("handlingName", "COQUETTE")],
                    vec![
                        text_el("fInitialDriveMaxFlatVel", "168"),
                        el("Item", &[("type", "WITNESS")], vec![]),
                    ],
                )],
            )],
        );
        let ops = diff_meta_trees(&base, &edited);
        assert!(ops.iter().any(|op| op.op == "set_text"
            && op.path.ends_with("Item[handlingName=COQUETTE]/fInitialDriveMaxFlatVel")
            && op.payload.as_deref() == Some("168")));
        assert!(ops.iter().any(|op| op.op == "append_child"
            && op.payload.as_deref().is_some_and(|p| p.contains("WITNESS") || p.contains("type"))));
        let doc = VpatchDocument {
            mod_name: "handling-tuner".into(),
            priority: 200,
            target: "common:/data/handling.meta".into(),
            ops,
        };
        let json = vpatch_to_json(&doc).unwrap();
        let parsed: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["schema"], "vise.xml_patch.v1");
        assert_eq!(parsed["mod"], "handling-tuner");
        assert_eq!(parsed["priority"], 200);
        assert_eq!(parsed["target"], "common:/data/handling.meta");
        let ops = parsed["ops"].as_array().unwrap();
        assert!(ops.iter().any(|op| op["op"] == "set_text" && op["value"] == "168"));
        assert!(ops.iter().any(|op| op["op"] == "append_child" && op.get("xml").is_some()));
    }
}
