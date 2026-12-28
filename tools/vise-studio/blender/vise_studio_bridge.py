# SPDX-License-Identifier: MIT
# Copyright (c) VISE Studio contributors
"""Clean-room Blender 4.x bridge addon for VISE Studio.

Import a bridge GLB (glTF Y-up -> Blender Z-up via the official importer),
edit, then export GLB plus an atomic ``vise.bridge.json`` sidecar so the
VISE Studio file watcher can reimport and offer Live Push.

Pure helpers at the top of this module do not need ``bpy`` and are unit-tested
outside Blender.
"""

from __future__ import annotations

import hashlib
import json
import os
import tempfile
from datetime import datetime, timezone

SCHEMA_VERSION = 1
COORDINATE_SPACE = "z_up_source_gltf_yup"
SIDECAR_NAME = "vise.bridge.json"
RAGE_MAX_VERTICES = 65535
LOD_NAMES = ("LOD_High", "LOD_Med", "LOD_Low", "LOD_VLow")
LOD_HINTS = ("high", "med", "low", "vlow", "auto")

try:
    import bpy
    from bpy.props import BoolProperty, EnumProperty, StringProperty
    from bpy.types import Operator, Panel, PropertyGroup
except ImportError:  # unit tests and py_compile hosts without Blender
    bpy = None
    BoolProperty = EnumProperty = StringProperty = None
    Operator = Panel = PropertyGroup = object


# ---------------------------------------------------------------------------
# Pure helpers (no bpy)
# ---------------------------------------------------------------------------

def sha256_file(path: str) -> str:
    """Hex SHA-256 of a file, read in chunks."""
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def utc_timestamp(now: datetime | None = None) -> str:
    moment = now or datetime.now(timezone.utc)
    if moment.tzinfo is None:
        moment = moment.replace(tzinfo=timezone.utc)
    return moment.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def build_sidecar(
    *,
    asset_id: str,
    glb_path: str,
    sha256: str,
    triangle_count: int,
    vertex_count: int,
    material_slots: list[str],
    lod_hint: str,
    timestamp_utc: str | None = None,
) -> dict:
    """Sidecar document the VISE Studio watcher consumes.

    ``coordinate_space`` records that the GLB is glTF Y-up, produced from a
    Blender Z-up edit. Counts are totals across exported meshes.
    """
    hint = lod_hint if lod_hint in LOD_HINTS else "auto"
    return {
        "schema": SCHEMA_VERSION,
        "asset_id": asset_id,
        "glb_path": os.path.abspath(glb_path),
        "sha256": sha256,
        "triangle_count": int(triangle_count),
        "vertex_count": int(vertex_count),
        "material_slots": list(material_slots),
        "lod_hint": hint,
        "timestamp_utc": timestamp_utc or utc_timestamp(),
        "coordinate_space": COORDINATE_SPACE,
    }


def atomic_write_json(path: str, payload: dict) -> None:
    """Write JSON via a temp file in the same directory, then replace.

    ``os.replace`` is atomic on the same volume, so a watcher never sees a
    half-written sidecar.
    """
    directory = os.path.dirname(os.path.abspath(path)) or "."
    os.makedirs(directory, exist_ok=True)
    fd, tmp_path = tempfile.mkstemp(prefix=".vise-bridge-", suffix=".json", dir=directory)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            json.dump(payload, handle, indent=2, sort_keys=True)
            handle.write("\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_path, path)
    except Exception:
        try:
            os.remove(tmp_path)
        except OSError:
            pass
        raise


def load_sidecar(path: str) -> dict | None:
    if not path or not os.path.isfile(path):
        return None
    with open(path, "r", encoding="utf-8") as handle:
        data = json.load(handle)
    if not isinstance(data, dict):
        return None
    return data


def sidecar_path_for_glb(glb_path: str) -> str:
    """Sidecar sits beside the GLB as ``vise.bridge.json``.

    One bridge file per directory matches the studio watcher. If several GLBs
    share a folder, pass an explicit sidecar path from the operator instead.
    """
    return os.path.join(os.path.dirname(os.path.abspath(glb_path)), SIDECAR_NAME)


def validate_rage_mesh(mesh_name: str, vertex_count: int, has_uvs: bool) -> list[str]:
    """RAGE drawable checks that matter before a Live Push.

    GTA V / RAGE mesh sections index vertices with 16-bit indices, so a single
    mesh above 65535 vertices will not import cleanly. Missing UVs break
    the material slot the game expects.
    """
    warnings: list[str] = []
    if vertex_count > RAGE_MAX_VERTICES:
        warnings.append(
            f"{mesh_name}: {vertex_count} vertices exceeds the RAGE 65535-per-mesh limit"
        )
    if not has_uvs:
        warnings.append(f"{mesh_name}: missing UV map (RAGE material slot expects TEXCOORD0)")
    return warnings


def summarize_meshes(meshes: list[dict]) -> tuple[int, int, list[str], list[str]]:
    """Fold per-mesh dicts into sidecar totals plus validator warnings.

    Each mesh dict: ``name``, ``vertices``, ``triangles``, ``material_slots``
    (list of strings), ``has_uvs`` (bool).
    """
    triangles = 0
    vertices = 0
    slots: list[str] = []
    warnings: list[str] = []
    seen = set()
    for mesh in meshes:
        name = str(mesh.get("name") or "mesh")
        vert_count = int(mesh.get("vertices") or 0)
        triangles += int(mesh.get("triangles") or 0)
        vertices += vert_count
        warnings.extend(validate_rage_mesh(name, vert_count, bool(mesh.get("has_uvs"))))
        for slot in mesh.get("material_slots") or []:
            label = str(slot)
            if label not in seen:
                seen.add(label)
                slots.append(label)
    return triangles, vertices, slots, warnings


def lod_collection_plan(existing: list[str]) -> list[str]:
    """Names that still need to be created."""
    have = set(existing)
    return [name for name in LOD_NAMES if name not in have]


# ---------------------------------------------------------------------------
# Blender integration
# ---------------------------------------------------------------------------

_SAVE_HANDLER = None


def _bridge_settings(context):
    return context.scene.vise_studio_bridge


def _selected_export_roots(context):
    """Mesh and armature objects in the selection (or the active object)."""
    selected = [obj for obj in context.selected_objects if obj.type in {"MESH", "ARMATURE"}]
    if selected:
        return selected
    active = context.view_layer.objects.active
    if active and active.type in {"MESH", "ARMATURE"}:
        return [active]
    return []


def _mesh_report(obj) -> dict:
    mesh = obj.data
    # Count loops/corners conservatively: triangles after a temporary eval would
    # be ideal, but we must not mutate the user's mesh. Polygon loop totals are
    # split into triangles the same way glTF export does (fan: n-2).
    triangles = 0
    for poly in mesh.polygons:
        if poly.loop_total >= 3:
            triangles += poly.loop_total - 2
    slots = [slot.material.name if slot.material else f"slot_{index}" for index, slot in enumerate(mesh.materials)]
    has_uvs = bool(mesh.uv_layers) and len(mesh.uv_layers) > 0
    return {
        "name": obj.name,
        "vertices": len(mesh.vertices),
        "triangles": triangles,
        "material_slots": slots,
        "has_uvs": has_uvs,
    }


def _tag_imported_objects(objects, source_path: str, meta: dict | None) -> None:
    for obj in objects:
        obj["vise_source_path"] = source_path
        if meta:
            if meta.get("asset_id"):
                obj["vise_asset_id"] = meta["asset_id"]
            obj["vise_bridge"] = json.dumps(meta, sort_keys=True)
        # glTF importer already applies the Y-up -> Z-up root conversion.
        # Keep a marker so a later export knows the round-trip space.
        obj["vise_coordinate_space"] = COORDINATE_SPACE


def _import_glb(filepath: str, context) -> dict:
    before = set(bpy.data.objects)
    # Official importer: glTF Y-up is converted to Blender Z-up. Normals, UVs,
    # material slots, and skins/armatures are imported (not recomputed away).
    bpy.ops.import_scene.gltf(
        filepath=filepath,
        import_pack_images=True,
        bone_heuristic="BLENDER",
        disable_bone_shape=False,
        import_shading="NORMALS",
    )
    new_objects = [obj for obj in bpy.data.objects if obj not in before]
    meta = load_sidecar(sidecar_path_for_glb(filepath))
    _tag_imported_objects(new_objects, os.path.abspath(filepath), meta)
    return {"objects": [obj.name for obj in new_objects], "sidecar": meta}


def _export_glb(context, filepath: str, asset_id: str, lod_hint: str) -> dict:
    roots = _selected_export_roots(context)
    if not roots:
        raise RuntimeError("Select a mesh or armature to send to VISE Studio")

    directory = os.path.dirname(os.path.abspath(filepath))
    os.makedirs(directory, exist_ok=True)

    meshes = []
    for obj in roots:
        if obj.type == "MESH":
            meshes.append(_mesh_report(obj))
        elif obj.type == "ARMATURE":
            for child in obj.children:
                if child.type == "MESH":
                    meshes.append(_mesh_report(child))

    # Export Blender Z-up as glTF Y-up. Keep custom split normals, UVs, skins.
    bpy.ops.export_scene.gltf(
        filepath=filepath,
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_apply=False,
        export_normals=True,
        export_materials="EXPORT",
        export_texcoords=True,
        export_skins=True,
        export_def_bones=True,
        export_animations=False,
    )

    triangles, vertices, slots, warnings = summarize_meshes(meshes)
    payload = build_sidecar(
        asset_id=asset_id or (roots[0].get("vise_asset_id") or roots[0].name),
        glb_path=filepath,
        sha256=sha256_file(filepath),
        triangle_count=triangles,
        vertex_count=vertices,
        material_slots=slots,
        lod_hint=lod_hint,
    )
    side_path = sidecar_path_for_glb(filepath)
    atomic_write_json(side_path, payload)

    for obj in roots:
        obj["vise_source_path"] = os.path.abspath(filepath)
        obj["vise_asset_id"] = payload["asset_id"]
        obj["vise_bridge"] = json.dumps(payload, sort_keys=True)
        obj["vise_coordinate_space"] = COORDINATE_SPACE

    return {"sidecar": side_path, "payload": payload, "warnings": warnings}


def _on_save_post(_dummy):
    """Ctrl+S hook. Silent when auto-sync is off or no bridge path is set."""
    if bpy is None:
        return
    scene = bpy.context.scene
    settings = getattr(scene, "vise_studio_bridge", None)
    if settings is None or not settings.auto_sync:
        return
    path = (settings.glb_path or "").strip()
    if not path:
        return
    try:
        result = _export_glb(bpy.context, bpy.path.abspath(path), settings.asset_id, settings.lod_hint)
    except Exception as exc:  # noqa: BLE001 — surface in the info bar, never block the save
        print(f"[VISE Studio] auto-sync skipped: {exc}")
        return
    for warning in result["warnings"]:
        print(f"[VISE Studio] {warning}")
    print(f"[VISE Studio] synced {result['sidecar']}")


def _ensure_lod_collections(parent_name: str = "VISE_LODs") -> list[str]:
    created = []
    root = bpy.data.collections.get(parent_name)
    if root is None:
        root = bpy.data.collections.new(parent_name)
        bpy.context.scene.collection.children.link(root)
        created.append(parent_name)
    existing = [child.name for child in root.children]
    for name in lod_collection_plan(existing):
        col = bpy.data.collections.new(name)
        root.children.link(col)
        created.append(name)
    return created


if bpy is not None:

    class VISE_PG_BridgeSettings(PropertyGroup):
        glb_path: StringProperty(
            name="Bridge GLB",
            description="GLB path the VISE Studio file watcher is observing",
            subtype="FILE_PATH",
            default="",
        )
        asset_id: StringProperty(
            name="Asset ID",
            description="Stable id written into vise.bridge.json",
            default="",
        )
        lod_hint: EnumProperty(
            name="LOD Hint",
            items=[
                ("auto", "Auto", "Let VISE Studio decide"),
                ("high", "High", "LOD_High"),
                ("med", "Med", "LOD_Med"),
                ("low", "Low", "LOD_Low"),
                ("vlow", "VLow", "LOD_VLow"),
            ],
            default="auto",
        )
        auto_sync: BoolProperty(
            name="Auto-Sync on Save",
            description="Ctrl+S also writes the bridge GLB and vise.bridge.json",
            default=False,
        )

    class VISE_OT_ImportGlb(Operator):
        bl_idname = "vise.import_glb"
        bl_label = "Import from VISE Studio"
        bl_description = "Import the bridge GLB (Y-up to Z-up) and attach sidecar metadata"
        bl_options = {"REGISTER", "UNDO"}

        def execute(self, context):
            settings = _bridge_settings(context)
            path = bpy.path.abspath(settings.glb_path) if settings.glb_path else ""
            if not path or not os.path.isfile(path):
                self.report({"ERROR"}, "Set a bridge GLB path that exists")
                return {"CANCELLED"}
            try:
                result = _import_glb(path, context)
            except Exception as exc:  # noqa: BLE001
                self.report({"ERROR"}, str(exc))
                return {"CANCELLED"}
            count = len(result["objects"])
            self.report({"INFO"}, f"Imported {count} object(s) from VISE Studio")
            return {"FINISHED"}

    class VISE_OT_ExportGlb(Operator):
        bl_idname = "vise.export_glb"
        bl_label = "Send / Sync to VISE Studio"
        bl_description = "Export selection to the bridge GLB and write vise.bridge.json"
        bl_options = {"REGISTER"}

        def execute(self, context):
            settings = _bridge_settings(context)
            path = bpy.path.abspath(settings.glb_path) if settings.glb_path else ""
            if not path:
                self.report({"ERROR"}, "Set a bridge GLB path first")
                return {"CANCELLED"}
            if not path.lower().endswith(".glb"):
                path = path + ".glb"
                settings.glb_path = path
            # Make sure export uses selection. If the user has an active mesh
            # but nothing selected, select the export roots.
            roots = _selected_export_roots(context)
            if not roots:
                self.report({"ERROR"}, "Select a mesh or armature")
                return {"CANCELLED"}
            for obj in context.view_layer.objects:
                obj.select_set(False)
            for obj in roots:
                obj.select_set(True)
                if obj.type == "ARMATURE":
                    for child in obj.children:
                        if child.type == "MESH":
                            child.select_set(True)
            context.view_layer.objects.active = roots[0]
            try:
                result = _export_glb(context, path, settings.asset_id, settings.lod_hint)
            except Exception as exc:  # noqa: BLE001
                self.report({"ERROR"}, str(exc))
                return {"CANCELLED"}
            for warning in result["warnings"]:
                self.report({"WARNING"}, warning)
            self.report({"INFO"}, f"Synced {os.path.basename(result['sidecar'])}")
            return {"FINISHED"}

    class VISE_OT_MakeLodCollections(Operator):
        bl_idname = "vise.make_lod_collections"
        bl_label = "Create LOD Collections"
        bl_description = "Ensure LOD_High, LOD_Med, LOD_Low, and LOD_VLow exist"
        bl_options = {"REGISTER", "UNDO"}

        def execute(self, context):
            created = _ensure_lod_collections()
            if created:
                self.report({"INFO"}, "Created " + ", ".join(created))
            else:
                self.report({"INFO"}, "LOD collections already exist")
            return {"FINISHED"}

    class VISE_OT_ValidateRage(Operator):
        bl_idname = "vise.validate_rage"
        bl_label = "Validate RAGE Slots"
        bl_description = "Warn when a mesh exceeds 65535 vertices or has no UVs"
        bl_options = {"REGISTER"}

        def execute(self, context):
            roots = _selected_export_roots(context)
            if not roots:
                self.report({"ERROR"}, "Select a mesh or armature")
                return {"CANCELLED"}
            meshes = []
            for obj in roots:
                if obj.type == "MESH":
                    meshes.append(_mesh_report(obj))
                elif obj.type == "ARMATURE":
                    for child in obj.children:
                        if child.type == "MESH":
                            meshes.append(_mesh_report(child))
            _triangles, _vertices, _slots, warnings = summarize_meshes(meshes)
            if not warnings:
                self.report({"INFO"}, f"RAGE check ok ({len(meshes)} mesh(es))")
            else:
                for warning in warnings:
                    self.report({"WARNING"}, warning)
            return {"FINISHED"}

    class VISE_PT_BridgePanel(Panel):
        bl_label = "VISE Studio"
        bl_idname = "VISE_PT_bridge"
        bl_space_type = "VIEW_3D"
        bl_region_type = "UI"
        bl_category = "VISE Studio"

        def draw(self, context):
            layout = self.layout
            settings = _bridge_settings(context)
            col = layout.column(align=True)
            col.prop(settings, "glb_path")
            col.prop(settings, "asset_id")
            col.prop(settings, "lod_hint")
            col.separator()
            col.operator("vise.import_glb", icon="IMPORT")
            col.operator("vise.export_glb", icon="EXPORT")
            col.prop(settings, "auto_sync")
            col.separator()
            col.operator("vise.make_lod_collections", icon="OUTLINER_COLLECTION")
            col.operator("vise.validate_rage", icon="ERROR")

    _CLASSES = (
        VISE_PG_BridgeSettings,
        VISE_OT_ImportGlb,
        VISE_OT_ExportGlb,
        VISE_OT_MakeLodCollections,
        VISE_OT_ValidateRage,
        VISE_PT_BridgePanel,
    )


def register():
    if bpy is None:
        raise RuntimeError("vise_studio_bridge.register() requires Blender 4.0+")
    for cls in _CLASSES:
        bpy.utils.register_class(cls)
    bpy.types.Scene.vise_studio_bridge = bpy.props.PointerProperty(type=VISE_PG_BridgeSettings)
    global _SAVE_HANDLER
    _SAVE_HANDLER = _on_save_post
    if _SAVE_HANDLER not in bpy.app.handlers.save_post:
        bpy.app.handlers.save_post.append(_SAVE_HANDLER)


def unregister():
    if bpy is None:
        return
    global _SAVE_HANDLER
    if _SAVE_HANDLER is not None and _SAVE_HANDLER in bpy.app.handlers.save_post:
        bpy.app.handlers.save_post.remove(_SAVE_HANDLER)
    _SAVE_HANDLER = None
    if hasattr(bpy.types.Scene, "vise_studio_bridge"):
        del bpy.types.Scene.vise_studio_bridge
    for cls in reversed(_CLASSES):
        bpy.utils.unregister_class(cls)


bl_info = {
    "name": "VISE Studio Bridge",
    "author": "VISE Studio",
    "version": (1, 0, 0),
    "blender": (4, 0, 0),
    "location": "View3D > Sidebar > VISE Studio",
    "description": "Import and live-sync GLB assets with VISE Studio (clean-room, MIT)",
    "warning": "",
    "doc_url": "",
    "category": "Import-Export",
}


if __name__ == "__main__":
    register()
