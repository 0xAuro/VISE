# VISE Studio Bridge (Blender 4.x)

Clean-room MIT addon. Blender stays Z-up. The bridge GLB is glTF Y-up. A `vise.bridge.json` sidecar next to that GLB is what VISE Studio's file watcher reads before it offers **Live Push**.

## Install

1. Blender **4.0 or newer**.
2. Edit > Preferences > Add-ons > Install.
3. Pick `tools/vise-studio/blender/vise_studio_bridge.py` (single-file addon).
4. Enable **Import-Export: VISE Studio Bridge**.
5. In the 3D Viewport, open the sidebar (N) and choose the **VISE Studio** tab.

## Workflow

1. Set **Bridge GLB** to the `.glb` path your VISE Studio project is watching. Set **Asset ID** if you want a stable id; otherwise the object name is used.
2. **Import from VISE Studio.** The official glTF importer converts Y-up to Blender Z-up and keeps vertex normals, UVs, material slots, and the armature. If `vise.bridge.json` is beside the file, its metadata is stored on each imported object (`vise_source_path`, `vise_asset_id`, `vise_bridge`).
3. Edit. Optional: **Create LOD Collections** adds `LOD_High`, `LOD_Med`, `LOD_Low`, and `LOD_VLow` under `VISE_LODs`. Put one mesh (or armature) in the collection you mean to push, and set **LOD Hint** to match.
4. Select the mesh or armature. **Validate RAGE Slots** warns when any mesh is over **65535** vertices or has no UV map.
5. **Send / Sync to VISE Studio** writes the GLB (selection only, Blender Z-up exported as glTF Y-up, normals, UVs, materials, skin) and replaces `vise.bridge.json` atomically.

Sidecar (`schema: 1`): `asset_id`, `glb_path`, `sha256`, `triangle_count`, `vertex_count`, `material_slots`, `lod_hint`, `timestamp_utc`, `coordinate_space: "z_up_source_gltf_yup"`.

6. Turn on **Auto-Sync on Save**. `Ctrl+S` runs the same export through `bpy.app.handlers.save_post`. The `.blend` save still finishes if the bridge path is empty; the addon only prints a skip line.

The watcher sees the new GLB hash plus the sidecar and can reimport, then you hit Live Push in VISE Studio.

## Notes

- One sidecar per directory (`vise.bridge.json` next to the GLB). Point **Bridge GLB** at the file you want that directory to publish.
- Export uses the current selection. Armatures include direct child meshes in the counts and the validator.
- This addon does not talk to the game, RPF archives, or the Rust crates. The files are the API.
