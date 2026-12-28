# VISE Studio

Desktop IDE for VISE loose assets. Tauri v2 shell, thirteen Rust workers, and a Vice Dusk WebGL2 frontend. Build pin **1.0.2.1**. App version **0.1.0**. Identifier `website.vise.studio`.

## What it does

- Explorer with RAGE and loose chips, support badges, and conflict status from the runner tree.
- Calibration props (`cube`, `pillar`, `vehicle_proxy`) as `VMESH1`, plus `.obj`, `.glb`, and drawable bounds.
- BC1 / BC3 / BC5 / BC7 `.dgtex` encode and `VIMG1` decode. `.ttpf` is inspected.
- PSIN, RBF0, `.zmap`, `.ztyp`, `.zbn`, RSC8, and RPF9 prefix carve (no TOC keys).
- `.vpatch.json` (`vise.xml_patch.v1`) from two meta trees.
- Timecycle and weapon tuning JSON, then `vise.mod.json` inside a stored ZIP.
- Live push of loose files only. `.rpf` and `skipped_loaded` are refused.
- DevBridge health, reload, eval, perf, and screenshot on `127.0.0.1:19660`.
- JOAAT-32, FNV-64, Murmur3-64, and the name dictionary.

## Layout

| Path | Role |
| --- | --- |
| `crates/vise-*` | Workers. Shared DTOs live in `vise-studio-api`. |
| `src-tauri/` | Tauri v2 app. Commands in `src/commands.rs`. |
| `web/` | Frontend modules plus `index.html` / `app.js`. |
| `blender/vise_studio_bridge.py` | Writes `vise.bridge.json` next to an exported GLB. |

`poll_blender_bridge` reads that sidecar and skips it when the sha256 has not changed.

The window is 1600×900 (minimum 1100×680). `frontendDist` is `../web`. Icons match the VISE Manager Tauri set. If `window.__TAURI__` is missing, `app.js` stays on a browser preview with the calibration viewport.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+K | Command palette |
| Ctrl+1 … Ctrl+5 and 1 … 5 | Mode |
| Ctrl+Enter | Push Live |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| F | Frame selection |
| W / E / R | Translate / rotate / scale |
| F5 | DevBridge poll |

## Build and test

```powershell
node --check tools/vise-studio/web/app.js
$env:CARGO_TARGET_DIR = "D:\Temp\vise-studio-target"
cargo test --manifest-path tools/vise-studio/Cargo.toml --workspace
cargo build --manifest-path tools/vise-studio/Cargo.toml -p vise-studio --release
D:\Temp\vise-studio-target\release\VISE-Studio.exe --version
D:\Temp\vise-studio-target\release\VISE-Studio.exe --self-test
python scripts/check-repo-integrity.py
```

`--version` prints `VISE Studio 0.1.0`. `--self-test` checks the calibration mesh, a BC7 `.dgtex` → `VIMG1` roundtrip, PSIN / `.vpatch`, an RPF9 carve, an RSC8 roundtrip, and a `vise.mod.json` ZIP. It exits 0.

Do not put secrets or RPF TOC keys in this tree. The carver only reports magics.
