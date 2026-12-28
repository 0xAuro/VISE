//! glTF 2.0 binary (`.glb`) reader. First mesh primitive, embedded BIN only.

use crate::axes::{aabb_of, y_up_to_z_up};
use serde_json::Value;
use vise_studio_api::{MeshBuffers, StudioError, StudioResult};

const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;

/// Parse a GLB 2.0 blob into Z-up [`MeshBuffers`].
///
/// `POSITION` is required. `NORMAL`, `TEXCOORD_0`, `JOINTS_0`, `WEIGHTS_0`,
/// and `indices` (`UNSIGNED_SHORT` or `UNSIGNED_INT`) are read when present.
/// The AABB is recomputed from the converted positions.
pub fn import_glb(bytes: &[u8]) -> StudioResult<MeshBuffers> {
    if bytes.len() < 12 {
        return Err(StudioError::invalid_format("GLB header is truncated").with_offset(0));
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    if magic != 0x4654_6C67 {
        return Err(StudioError::invalid_format("GLB magic mismatch").with_offset(0));
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != 2 {
        return Err(StudioError::invalid_format(format!(
            "unsupported GLB version {version}"
        ))
        .with_offset(4));
    }
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if total != bytes.len() {
        return Err(StudioError::invalid_format(format!(
            "GLB length {total} does not match buffer {}",
            bytes.len()
        ))
        .with_offset(8));
    }
    if total < 20 {
        return Err(StudioError::invalid_format("GLB has no JSON chunk").with_offset(12));
    }

    let mut offset = 12usize;
    let mut json: Option<&[u8]> = None;
    let mut bin: Option<&[u8]> = None;
    let mut chunk_index = 0u32;
    while offset + 8 <= total {
        let chunk_len = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let chunk_type = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        if chunk_len % 4 != 0 {
            return Err(StudioError::invalid_format(format!(
                "GLB chunk {chunk_index} length {chunk_len} is not a multiple of 4"
            ))
            .with_offset(offset as u64));
        }
        let data_at = offset + 8;
        let data_end = data_at.checked_add(chunk_len).ok_or_else(|| {
            StudioError::out_of_bounds("GLB chunk length overflow").with_offset(offset as u64)
        })?;
        if data_end > total {
            return Err(StudioError::out_of_bounds(format!(
                "GLB chunk {chunk_index} overruns the file"
            ))
            .with_offset(offset as u64));
        }
        let data = &bytes[data_at..data_end];
        if chunk_index == 0 && chunk_type != JSON_CHUNK {
            return Err(StudioError::invalid_format("first GLB chunk must be JSON")
                .with_offset(offset as u64));
        }
        match chunk_type {
            JSON_CHUNK => {
                if json.is_some() {
                    return Err(StudioError::invalid_format("duplicate JSON chunk")
                        .with_offset(offset as u64));
                }
                json = Some(data);
            }
            BIN_CHUNK => {
                if bin.is_some() {
                    return Err(StudioError::invalid_format("duplicate BIN chunk")
                        .with_offset(offset as u64));
                }
                bin = Some(data);
            }
            _ => {}
        }
        offset = data_end;
        chunk_index += 1;
    }
    if offset != total {
        return Err(StudioError::invalid_format("truncated GLB chunk header")
            .with_offset(offset as u64));
    }
    let json = json.ok_or_else(|| StudioError::invalid_format("GLB is missing the JSON chunk"))?;
    let bin = bin.unwrap_or(&[]);
    let text = std::str::from_utf8(json).map_err(|_| {
        StudioError::invalid_format("GLB JSON chunk is not utf-8")
    })?;
    let root: Value = serde_json::from_str(text.trim_end()).map_err(|err| {
        StudioError::invalid_format(format!("GLB JSON parse failed: {err}"))
    })?;

    let asset_version = root
        .get("asset")
        .and_then(|a| a.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !asset_version.starts_with("2.") {
        return Err(StudioError::invalid_format(format!(
            "unsupported glTF asset version '{asset_version}'"
        )));
    }

    let mesh = root
        .get("meshes")
        .and_then(|m| m.as_array())
        .and_then(|m| m.first())
        .ok_or_else(|| StudioError::invalid_format("glTF has no meshes"))?;
    let primitive = mesh
        .get("primitives")
        .and_then(|p| p.as_array())
        .and_then(|p| p.first())
        .ok_or_else(|| StudioError::invalid_format("glTF mesh has no primitives"))?;
    let attributes = primitive
        .get("attributes")
        .ok_or_else(|| StudioError::invalid_format("glTF primitive has no attributes"))?;

    let accessors = root
        .get("accessors")
        .and_then(|v| v.as_array())
        .ok_or_else(|| StudioError::invalid_format("glTF has no accessors"))?;
    let views = root
        .get("bufferViews")
        .and_then(|v| v.as_array())
        .ok_or_else(|| StudioError::invalid_format("glTF has no bufferViews"))?;
    let buffers = root.get("buffers").and_then(|v| v.as_array());
    if let Some(buffers) = buffers {
        if let Some(buffer) = buffers.first() {
            if buffer.get("uri").is_some() {
                return Err(StudioError::invalid_format(
                    "external glTF buffers are not supported",
                ));
            }
            if let Some(len) = json_u32(buffer.get("byteLength")) {
                if len as usize > bin.len() {
                    return Err(StudioError::out_of_bounds(format!(
                        "buffer byteLength {len} exceeds BIN chunk {}",
                        bin.len()
                    )));
                }
            }
        }
    }

    let position_acc = attr_index(attributes, "POSITION")?;
    let positions_y = read_vec3(bin, views, accessors, position_acc)?;
    if positions_y.is_empty() {
        return Err(StudioError::invalid_format("POSITION accessor is empty"));
    }
    let positions: Vec<[f32; 3]> = positions_y.into_iter().map(y_up_to_z_up).collect();
    let vertex_count = positions.len();

    let normals = if attributes.get("NORMAL").is_some() {
        let acc = attr_index(attributes, "NORMAL")?;
        let raw = read_vec3(bin, views, accessors, acc)?;
        if raw.len() != vertex_count {
            return Err(StudioError::invalid_format(
                "NORMAL count does not match POSITION",
            ));
        }
        raw.into_iter().map(y_up_to_z_up).collect()
    } else {
        Vec::new()
    };

    let uvs = if attributes.get("TEXCOORD_0").is_some() {
        let acc = attr_index(attributes, "TEXCOORD_0")?;
        let raw = read_vec2(bin, views, accessors, acc)?;
        if raw.len() != vertex_count {
            return Err(StudioError::invalid_format(
                "TEXCOORD_0 count does not match POSITION",
            ));
        }
        raw
    } else {
        Vec::new()
    };

    let (joints, weights) = if attributes.get("JOINTS_0").is_some()
        || attributes.get("WEIGHTS_0").is_some()
    {
        let joints_acc = attr_index(attributes, "JOINTS_0")?;
        let weights_acc = attr_index(attributes, "WEIGHTS_0")?;
        let joints = read_joints(bin, views, accessors, joints_acc)?;
        let weights = read_vec4(bin, views, accessors, weights_acc)?;
        if joints.len() != vertex_count || weights.len() != vertex_count {
            return Err(StudioError::invalid_format(
                "JOINTS_0 / WEIGHTS_0 count does not match POSITION",
            ));
        }
        (joints, weights)
    } else {
        (Vec::new(), Vec::new())
    };

    let indices = if let Some(index_value) = primitive.get("indices") {
        let acc = json_u32(Some(index_value)).ok_or_else(|| {
            StudioError::invalid_format("primitive indices is not an accessor index")
        })?;
        read_indices(bin, views, accessors, acc, vertex_count)?
    } else {
        return Err(StudioError::invalid_format(
            "glTF primitive is missing indices",
        ));
    };

    let name = mesh
        .get("name")
        .and_then(|v| v.as_str())
        .or_else(|| {
            root.get("nodes")
                .and_then(|n| n.as_array())
                .and_then(|n| n.first())
                .and_then(|n| n.get("name"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("mesh")
        .to_string();

    let material = primitive
        .get("material")
        .and_then(|v| json_u32(Some(v)))
        .and_then(|index| {
            root.get("materials")
                .and_then(|m| m.as_array())
                .and_then(|m| m.get(index as usize))
                .and_then(|m| m.get("name"))
                .and_then(|n| n.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();

    let (aabb_min, aabb_max) = aabb_of(&positions);
    Ok(MeshBuffers {
        name,
        material,
        lod: 0,
        positions,
        normals,
        uvs,
        indices,
        joints,
        weights,
        aabb_min,
        aabb_max,
    })
}

fn attr_index(attributes: &Value, name: &str) -> StudioResult<u32> {
    json_u32(attributes.get(name)).ok_or_else(|| {
        StudioError::invalid_format(format!("missing or invalid {name} accessor"))
    })
}

struct View {
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

fn lookup_view(views: &[Value], index: u32) -> StudioResult<View> {
    let view = views.get(index as usize).ok_or_else(|| {
        StudioError::out_of_bounds(format!("bufferView {index} is missing"))
    })?;
    let buffer = json_u32(view.get("buffer")).unwrap_or(0);
    if buffer != 0 {
        return Err(StudioError::invalid_format(
            "only buffer 0 (the GLB BIN chunk) is supported",
        ));
    }
    let byte_offset = json_u32(view.get("byteOffset")).unwrap_or(0) as usize;
    let byte_length = json_u32(view.get("byteLength")).ok_or_else(|| {
        StudioError::invalid_format(format!("bufferView {index} is missing byteLength"))
    })? as usize;
    let byte_stride = json_u32(view.get("byteStride")).map(|v| v as usize);
    Ok(View {
        byte_offset,
        byte_length,
        byte_stride,
    })
}

struct AccMeta {
    view: View,
    byte_offset: usize,
    component_type: u32,
    count: usize,
    ty: String,
}

fn lookup_accessor(views: &[Value], accessors: &[Value], index: u32) -> StudioResult<AccMeta> {
    let acc = accessors.get(index as usize).ok_or_else(|| {
        StudioError::out_of_bounds(format!("accessor {index} is missing"))
    })?;
    let view_index = json_u32(acc.get("bufferView")).ok_or_else(|| {
        StudioError::invalid_format(format!("accessor {index} has no bufferView"))
    })?;
    let view = lookup_view(views, view_index)?;
    let byte_offset = json_u32(acc.get("byteOffset")).unwrap_or(0) as usize;
    let component_type = json_u32(acc.get("componentType")).ok_or_else(|| {
        StudioError::invalid_format(format!("accessor {index} has no componentType"))
    })?;
    let count = json_u32(acc.get("count")).ok_or_else(|| {
        StudioError::invalid_format(format!("accessor {index} has no count"))
    })? as usize;
    let ty = acc
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(AccMeta {
        view,
        byte_offset,
        component_type,
        count,
        ty,
    })
}

fn component_size(component_type: u32) -> StudioResult<usize> {
    match component_type {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        other => Err(StudioError::invalid_format(format!(
            "unsupported componentType {other}"
        ))),
    }
}

fn type_width(ty: &str) -> StudioResult<usize> {
    match ty {
        "SCALAR" => Ok(1),
        "VEC2" => Ok(2),
        "VEC3" => Ok(3),
        "VEC4" => Ok(4),
        other => Err(StudioError::invalid_format(format!(
            "unsupported accessor type {other}"
        ))),
    }
}

fn element_at<'a>(bin: &'a [u8], meta: &AccMeta) -> StudioResult<(usize, usize, usize)> {
    let comp = component_size(meta.component_type)?;
    let width = type_width(&meta.ty)?;
    let tightly = comp * width;
    let stride = meta.view.byte_stride.unwrap_or(tightly);
    if stride < tightly {
        return Err(StudioError::invalid_format(
            "bufferView byteStride is smaller than the accessor element",
        ));
    }
    let start = meta
        .view
        .byte_offset
        .checked_add(meta.byte_offset)
        .ok_or_else(|| StudioError::out_of_bounds("accessor offset overflow"))?;
    if start % comp != 0 {
        return Err(StudioError::invalid_format(
            "accessor byte offset is not aligned to its component size",
        ));
    }
    let view_end = meta
        .view
        .byte_offset
        .checked_add(meta.view.byte_length)
        .ok_or_else(|| StudioError::out_of_bounds("bufferView range overflow"))?;
    if meta.count > 0 {
        let last = start
            .checked_add(
                (meta.count - 1)
                    .checked_mul(stride)
                    .ok_or_else(|| StudioError::out_of_bounds("accessor span overflow"))?,
            )
            .and_then(|v| v.checked_add(tightly))
            .ok_or_else(|| StudioError::out_of_bounds("accessor span overflow"))?;
        if last > view_end || view_end > bin.len() || start > bin.len() {
            return Err(StudioError::out_of_bounds(format!(
                "accessor spans past the buffer (need {last}, view ends {view_end}, bin {})",
                bin.len()
            )));
        }
    }
    Ok((start, stride, tightly))
}

fn read_vec3(
    bin: &[u8],
    views: &[Value],
    accessors: &[Value],
    index: u32,
) -> StudioResult<Vec<[f32; 3]>> {
    let meta = lookup_accessor(views, accessors, index)?;
    if meta.ty != "VEC3" || meta.component_type != FLOAT {
        return Err(StudioError::invalid_format(
            "expected VEC3 FLOAT accessor",
        ));
    }
    let (start, stride, _) = element_at(bin, &meta)?;
    let mut out = Vec::with_capacity(meta.count);
    for i in 0..meta.count {
        let at = start + i * stride;
        out.push([
            f32_at(bin, at)?,
            f32_at(bin, at + 4)?,
            f32_at(bin, at + 8)?,
        ]);
    }
    Ok(out)
}

fn read_vec2(
    bin: &[u8],
    views: &[Value],
    accessors: &[Value],
    index: u32,
) -> StudioResult<Vec<[f32; 2]>> {
    let meta = lookup_accessor(views, accessors, index)?;
    if meta.ty != "VEC2" || meta.component_type != FLOAT {
        return Err(StudioError::invalid_format(
            "expected VEC2 FLOAT accessor",
        ));
    }
    let (start, stride, _) = element_at(bin, &meta)?;
    let mut out = Vec::with_capacity(meta.count);
    for i in 0..meta.count {
        let at = start + i * stride;
        out.push([f32_at(bin, at)?, f32_at(bin, at + 4)?]);
    }
    Ok(out)
}

fn read_vec4(
    bin: &[u8],
    views: &[Value],
    accessors: &[Value],
    index: u32,
) -> StudioResult<Vec<[f32; 4]>> {
    let meta = lookup_accessor(views, accessors, index)?;
    if meta.ty != "VEC4" || meta.component_type != FLOAT {
        return Err(StudioError::invalid_format(
            "expected VEC4 FLOAT accessor",
        ));
    }
    let (start, stride, _) = element_at(bin, &meta)?;
    let mut out = Vec::with_capacity(meta.count);
    for i in 0..meta.count {
        let at = start + i * stride;
        out.push([
            f32_at(bin, at)?,
            f32_at(bin, at + 4)?,
            f32_at(bin, at + 8)?,
            f32_at(bin, at + 12)?,
        ]);
    }
    Ok(out)
}

fn read_joints(
    bin: &[u8],
    views: &[Value],
    accessors: &[Value],
    index: u32,
) -> StudioResult<Vec<[u16; 4]>> {
    let meta = lookup_accessor(views, accessors, index)?;
    if meta.ty != "VEC4" || meta.component_type != UNSIGNED_SHORT {
        return Err(StudioError::invalid_format(
            "expected VEC4 UNSIGNED_SHORT JOINTS_0",
        ));
    }
    let (start, stride, _) = element_at(bin, &meta)?;
    let mut out = Vec::with_capacity(meta.count);
    for i in 0..meta.count {
        let at = start + i * stride;
        out.push([
            u16_at(bin, at)?,
            u16_at(bin, at + 2)?,
            u16_at(bin, at + 4)?,
            u16_at(bin, at + 6)?,
        ]);
    }
    Ok(out)
}

fn read_indices(
    bin: &[u8],
    views: &[Value],
    accessors: &[Value],
    index: u32,
    vertex_count: usize,
) -> StudioResult<Vec<u32>> {
    let meta = lookup_accessor(views, accessors, index)?;
    if meta.ty != "SCALAR" {
        return Err(StudioError::invalid_format("index accessor must be SCALAR"));
    }
    if meta.component_type != UNSIGNED_SHORT && meta.component_type != UNSIGNED_INT {
        return Err(StudioError::invalid_format(
            "index accessor must be UNSIGNED_SHORT or UNSIGNED_INT",
        ));
    }
    let (start, stride, _) = element_at(bin, &meta)?;
    let mut out = Vec::with_capacity(meta.count);
    for i in 0..meta.count {
        let at = start + i * stride;
        let value = if meta.component_type == UNSIGNED_SHORT {
            u16_at(bin, at)? as u32
        } else {
            u32_at(bin, at)?
        };
        if vertex_count == 0 || value as usize >= vertex_count {
            return Err(StudioError::out_of_bounds(format!(
                "index {value} at slot {i} is outside 0..{vertex_count}"
            )));
        }
        out.push(value);
    }
    Ok(out)
}

fn f32_at(bin: &[u8], at: usize) -> StudioResult<f32> {
    let b = take4(bin, at)?;
    Ok(f32::from_le_bytes(b))
}

fn u16_at(bin: &[u8], at: usize) -> StudioResult<u16> {
    if at + 2 > bin.len() {
        return Err(StudioError::out_of_bounds("u16 read past BIN").with_offset(at as u64));
    }
    Ok(u16::from_le_bytes([bin[at], bin[at + 1]]))
}

fn u32_at(bin: &[u8], at: usize) -> StudioResult<u32> {
    let b = take4(bin, at)?;
    Ok(u32::from_le_bytes(b))
}

fn take4(bin: &[u8], at: usize) -> StudioResult<[u8; 4]> {
    if at + 4 > bin.len() {
        return Err(StudioError::out_of_bounds("u32 read past BIN").with_offset(at as u64));
    }
    Ok([bin[at], bin[at + 1], bin[at + 2], bin[at + 3]])
}

fn json_u32(value: Option<&Value>) -> Option<u32> {
    let value = value?;
    if let Some(n) = value.as_u64() {
        return u32::try_from(n).ok();
    }
    if let Some(n) = value.as_i64() {
        return u32::try_from(n).ok();
    }
    None
}
