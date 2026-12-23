# ViceHook compatibility ABI

The bridge reports `getHookVersion() == 0x001E00` (`0.30.0-compat`) and exports
212 names. Five are VISE host bindings. The remaining 207 cover all 196 SDK
functions through 0.20.0, `vehicleModFits` from 0.21.0, and the nine
`animScene*` functions and `phoneReminders` from 0.30.0. The version alone
cannot tell a plugin whether every function it imports is available.

[`vicehook.def`](vicehook.def) fixes VISE ordinals 1 through 212. The
[0.17.0 list](exports0170.inc) contains 152 names and the
[0.20.0 list](exports0200.inc) adds 44. The later declarations live in
[`sdk/compat/vicehook/main.h`](../../sdk/compat/vicehook/main.h).
C11 fixtures check public constants and structure layouts.

## Loading with upstream ViceHook

If a single upstream `ViceHook.dll` is already active, VISE leaves its host
state alone. It checks the script and native entry points and, when present,
the packed version returned by `getHookVersion` (at least 0.1.0). It checks
each mod's named imports, including delay imports and local dependencies,
before Windows loads the mod. VISE skips resident filenames. Only mods loaded
by VISE receive a load notification from VISE.

Use named imports for portability. For example, ordinal 20 is `scriptRegister`
in this bridge and `audioPlayAt` in upstream 0.30.0. VISE rejects ordinal
imports when delegating because the intended function cannot be verified.

## Missing SDK functions through 0.30.0

The [upstream ABI manifest](https://github.com/0x000NULL/vicehook/blob/v0.30.0/sdk/abi/exports.txt)
lists 316 functions, of which **109** are absent from this bridge. The
[release DLL](https://github.com/0x000NULL/vicehook/releases/tag/v0.30.0)
also exports `vise_menu_get_ext_v1`, a VISE menu integration outside the
ViceHook SDK. Use the [versioned header](https://github.com/0x000NULL/vicehook/blob/v0.30.0/sdk/inc/main.h)
for signatures, data layouts and thread requirements.

| First release | Missing | Functions |
| --- | ---: | --- |
| 0.21.0 | 30 | `textStyleCreate`, `drawTextStyled`, `drawGameText`, `layerBegin`, `layerEnd`, `layerDraw`, `layerFree`, `drawBlur`, `catalogGet`, `catalogGetError`, `vehiclePartValue`, `poolCapacity`, `vehiclePlateGet`, `vehiclePlateSet`, `updatesState`, `updatesAnswer`, `updatesCheck`, `updatesStatus`, `updatesList`, `captureScreen`, `captureScreenState`, `inputOwnerPush`, `inputOwnerPop`, `inputOwnerIsTop`, `inputOwnerTop`, `entityOwnerSet`, `entityOwnerGet`, `entitiesOwnedBy`, `getPluginNeeds`, `supportBundle` |
| 0.22.0 | 7 | `thumbGet`, `thumbGetError`, `vehicleHandlingSet`, `vehicleHandlingGet`, `vehicleHandlingReset`, `scriptSpawnCount`, `scriptSpawnCounts` |
| 0.23.0 | 1 | `pedsDressed` |
| 0.24.0 | 10 | `drawGradient`, `clipBegin`, `clipEnd`, `radioStationAdd`, `radioStationRemove`, `radioStationIcon`, `radioStationTune`, `radioStationNow`, `phoneScreenShow`, `phoneScreenOpen` |
| 0.25.0 | 4 | `textureSwapAdd`, `textureSwapRemove`, `textureReplace`, `textureSwapReads` |
| 0.26.0 | 2 | `phoneHomeApps`, `phoneFocusedApp` |
| 0.27.0 | 3 | `paintNearest`, `vehiclePaintNearest`, `phoneHomeStatus` |
| 0.28.1 | 11 | `pedBoneTransformSet`, `pedBoneTransformClear`, `pauseRowAdd`, `pauseRowRemove`, `pauseRowInfo`, `pedWorn`, `pedWornRemove`, `pedWornRemoveCategories`, `pedBody`, `pedBodySet`, `phoneHomeGeneration` |
| 0.29.2 | 41 | `vehicleSirenTraffic`, `cameraViewMode`, `cameraViewModeSet`, `weaponStatGet`, `weaponStatSet`, `weaponStatClear`, `pedAmmo`, `pedAmmoSet`, `vehiclePedal`, `itemInfoAdd`, `itemInfoRemove`, `itemInfoHas`, `awardAdd`, `awardRemove`, `awardHas`, `itemPriceAdd`, `itemPriceRemove`, `itemPriceHas`, `vehicleWheels`, `wardrobeItems`, `wheelItemAdd`, `wheelItemRemove`, `wheelItemHas`, `pauseRowPass`, `alertOpen`, `alertUpdate`, `alertPoll`, `alertState`, `alertClose`, `settingsSectionAdd`, `settingsSectionRemove`, `settingsRowAdd`, `settingsRowRemove`, `pedWornKeys`, `pedWornEquip`, `phoneThreads`, `phoneMessages`, `phoneMessageState`, `phoneContacts`, `phoneSims`, `phoneSimThreads` |

## Bridge behavior

The 0.16.0 text-label overrides keep a synchronized local cache and queue changes
for VISE's text-label natives on the game thread. The cache also retains original
label text for reads from other threads. Each plugin's overrides are restored on
reload. Text labels accept up to 511 UTF-8 bytes and 256 simultaneous overrides.

Prompts use the host game UI table, including an appended control-action entry.
`game-picture:` resolves pictures with an accessible source in that pipeline;
loading dictionaries return `-2`, and unavailable pictures return `-1`.
`pictureDictionaryLoad`, `uiPictureSwap`, and `uiPictureRestore` route through
the Game UI texture-set and picture-binding hooks with per-plugin cleanup on
reload.

Overlay drawing supports sub-rectangle blitting (`drawImagePart`) and cached
CPU signed-distance-field rendering (`drawImagePartSdf`) in Direct2D.

The bridge normally submits a single RGBA picture to the DX12 HUD. Kerosene
v0.14.5-alpha checks for a separate `ViceHookOverlay` window and can report
`overlay not created` on this path. Check the bridge's `overlay: ready` line
for the backend and target window. If the HUD stops calling the bridge for
one second, the bridge can show the same picture in a click-through window
owned by the foreground game window (`sgaWindowClass`). This works without
shared DX12 hooks. The window closes when the HUD resumes, the game loses
focus or there is nothing to draw. `enable_overlay=false` disables both paths.

Timecycle variable overrides (`timecycleVarGet`/`Set`/`Clear`) bind to VISE's
`VISE::_GET_TIMECYCLE_VAR`, `VISE::_SET_TIMECYCLE_VAR_OVERRIDE`, and
`VISE::_CLEAR_TIMECYCLE_VAR_OVERRIDE` natives. `pedBoneRotationSet`/`Clear`
bridge into VISE's pose FK override service (`vise_anim_pose_api_v1`) and
`PED::GET_PED_BONE_INDEX`. `itemCount` resolves ped inventory quantities via
`INVENTORY::_INVENTORY_GET_INVENTORY_ID_FROM_PED`,
`INVENTORY::_INVENTORY_GET_ITEM_QUANTITY_WITH_ITEMID`, and wardrobe queries.
`moneyAdd` supports wallet, stash, and BuckMe checking (`VISE::_BANK_CREDIT`),
and `moneyGet` reads wallet, stash, and bank balances when available.
`inputClaim`/`inputRelease`/`inputConflicts`/`inputClaimsText` maintain a
thread-safe key-combo conflict registry with automatic per-plugin cleanup.

Audio uses Media Foundation and XAudio2, with camera-distance attenuation updated
on the game thread. Mapped PE images are checked before the optional core handoff.

`getHookFeature` answers only exact export names. As with upstream, a symbol's
presence does not promise that its game backend is available. Host-specific
surfaces without a verified VISE backend (entity-pool enumeration, outfit
snapshots, marker introspection, per-plugin timings, arbitrary inline detours,
present callbacks, vicerpf/streamed atlas jobs, shop/award mutations, raw script
internals, and engine symbol/field reflection) return their documented
unavailable values and report feature 0.
