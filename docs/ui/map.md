# Map blip styles

[Back to the UI docs index](README.md)

`map_style_add` and `map_style_remove` (Luau `vise.gameui.map.style_add/style_remove`, facade
`GameUI.map.style` and `GameUI.map.remove_style`) give a mod blip styles of its own. On build
`1.0.2.1`, blips of two styles of ours have been seen beside the stock safehouse blip on the radar
and on the zoomed pause map, each with its own sprite colour and plate, one of them gone after its
style was removed, and the rest back after a hot reload. Not seen yet: a filter row that hides the
safehouse hiding ours with it (under the two rows tried, all of them stayed on the map).

The title draws a blip from its style, not from the blip: adding a blip names a style, and the
style supplies the sprite, the colours and the category that the pause map's filters test. A style
of ours has a parent style of the title's, a stock sprite and, optionally, the colours of the
sprite and of the plate behind it. A blip added with its hash draws on the map and the radar with
that sprite and those colours, and the title's own filters show it where they show the parent.

```luau
local GameUI = require("game_ui")
local map = GameUI.map

local style = map.style("my_mod_lookout", {
    parent = 0xFA79D23F,       -- BLIP_STYLE_SAFEHOUSE, also the default
    sprite = 0xD6D67A87,       -- a stock sprite
    sprite_color = 0xFF8000,   -- 0xRRGGBB
    frame_color = 0x203040,
})
if style then
    map.blip({ x = 1960.5, y = 1571.4, z = 5.5 }, { style = style })
end
vise.on_unload(function() GameUI.close_all() end)
```

- `parent` defaults to `BLIP_STYLE_SAFEHOUSE` (`0xFA79D23F`) and must be a style in the title's
  table; a parent the table lacks answers `NOT_FOUND`, and a style of ours cannot be a parent.
- `sprite` is a stock sprite hash; `0` (or none) keeps the parent's.
- `sprite_color` and `frame_color` are `0xRRGGBB`. Left out, the parent's colours stay. The
  safehouse style draws its glyph dark, so a stock sprite under it usually wants `sprite_color`.

## Names, holds and reloads

The same name gets the same hash back and replaces the style's fields. Each add holds the style
and each remove releases one hold; the style places blips while it is held, so a reloaded script
that adds its style while initializing keeps it when the old version's `GameUI.close_all()`
releases its own hold.

From C, names are shared by every caller. In Luau each script's names are its own: the plugin joins
the script's file name to them, so two scripts that both call a style `"lookout"` get two styles,
and every version of one script gets the same one. The 255-byte limit includes that prefix.
The plugin also keeps each script's holds:

- a script can release only holds it has (`not_found` otherwise);
- whatever a script still holds is released when it unloads, also when it is reloaded or removed
  without `GameUI.close_all()`;
- a new version that fails to start gives back its holds, and a style it changed gets the running
  version's look back.

The facade keeps one hold per name per script. Remove a style's blips before the style: a blip of a
style with no holds drops out of the pause map's filters. `GameUI.close_all()` removes blips first,
then the styles.

## Limits and results

A blip keeps its style's hash and the address of the look it was given, so neither is ever given to
anything else while the game runs, core restarts included. That bounds a session:

- **64 names.** A name keeps its hash for the session, held or not. The 65th different name answers
  `OUT_OF_MEMORY`.
- **256 looks.** A look is a parent, a sprite and its colours; the same look again (another name, a
  reload, a colour put back) reuses its record. A mod that changes a style's colour every tick uses
  up a look per new colour, and at the 257th different one `map_style_add` answers
  `OUT_OF_MEMORY` and the style keeps its current look.

| Result | When |
| --- | --- |
| `OK` | the style hash is written to `out_style` (`map_style_add`), or one hold is released |
| `INVALID_ARG` | a null style or output, `size` below `sizeof(vise_gameui_map_style_v1)`, an empty name or one with a control character (from Luau also a NUL inside the string), unknown flags, a colour above `0xFFFFFF`, a parent that is a style of ours, a remove of `0` |
| `NOT_FOUND` | a parent the title's table lacks; a remove of a hash with no hold (from Luau, one this script does not hold) |
| `OUT_OF_MEMORY` | the 65th name or the 257th look; nothing changes |
| `UNAVAILABLE` | off the script thread, the hooks are missing, or an add follows a map fault. Removal still releases holds after a fault |
| `NOT_SUPPORTED` | not build `1.0.2.1`, or a byte check failed; from Luau also a core whose table has no style calls |

`out_style` is `0` after any result but `OK`. With an older core, whose `vise_gameui_api_v1` ends
at `picture_bind` or at `text_key_release`, the Luau plugin still binds the bridge, and
`vise.gameui.map.style_add/style_remove` answer `not_supported`.

## What stays alive

- `vise_core` pins itself before the two detours go in and stays loaded until the game exits, so a
  title thread inside a detour or its stub never runs unloaded code. The hook classes never free a
  stub that went live.
- The records a blip holds (the style record and its sprite and colour components) live in a fixed
  pool in `vise_core` and are never changed or reused until the game exits.
- At core shutdown the detours stop reading the runtime first (`game_ui_map_stop`, which waits up to
  500 ms for a detour call still in), then both patches are taken out. A patch that cannot be taken
  out stays and passes every call to the title's own code (`game ui: map style hooks left in
  place`). A blip of ours still on the map keeps its look's records but drops out of the filters.
- A core restart in the same game keeps the names and the pool and drops the old start's holds:
  the same name gets its hash back, and its blips show again once a script holds the style.

## How the title finds a style

Addresses for `1.0.2.1`, relative to the image base.

- Adding a blip searches the title's sorted style table (address at `0x999AA00`, `u16` count after
  it, 0x28-byte entries) with `0x13CAC80`: the lowest entry whose key is not below the asked key,
  by unsigned compare, answering that entry's `+8` when its key matches, or null. A null answer
  makes the add fail.
- Applying a style applies its parent first (looked up the same way), then hands each of its
  components to the blip, which keeps the component's address. A record is
  `{parent, group, ?, count, components}`; group `0` leaves the blip's other styles on.
- A sprite component is `{vtable 0x63161F0, key at +8}` (16 bytes, as the factory at `0x1FBDA90`
  makes it). A colour component is 24 bytes (the factory at `0x1FBDAC0`): vtable `0x63163C0`, a
  slot mask at `+8` (`0x08` the glyph, `0x10` the plate), the colour at `+0x10` with red in the low
  byte, raw at `+0x14`. Each factory's bytes are checked from its allocation, 4 bytes in, past its
  `sub rsp`.
- The map, the radar and the map's hover draw a blip only when the style set test (`0x2A5D460`)
  finds one of the blip's styles in the set the filter chose, through the set lookup at
  `0x1D6340`.

## The two detours

- **The style search is replaced** with a `JumpHook` (its prologue branches, so nothing of it is
  moved): a hash of ours asked of the title's style table answers our record, every other search is
  the title's, ported in `title_style_search`. Hashes of ours are `0x4D53544C + slot`.
- **The style set test's call of the set lookup** (`0x2A5D487`) is retargeted with a `CallHook`: a
  style of ours is asked about as its parent, so a filter that shows the safehouse shows a style of
  ours whose parent is the safehouse. Any other hash is asked as it is.

Both install after the phone hooks, all or none, with the other threads suspended, since title
threads already run. 24 byte checks cover the search and its caller, the style apply, the sprite and
colour components and their draw, the style set test, its three callers and the set lookup; nothing
installs unless all 24 match (`game ui surfaces: ... map=ready (verified 24 of 24)`).

The detours take no lock: each slot's record pointer is an atomic that add and remove swap.
A fault in what a detour does differently from the title (answering our record, or asking the set
about the parent) turns map styles off until the game restarts: that call gets the title's own
answer, `vise.gameui.status()` says `map=disabled` and `GameUI.capabilities.map_styles` is `false`,
and from then on the search answers the title's keys only and the set test asks every hash as it
is.

A warning names the operation that faulted.

## Threading

`map_style_add` and `map_style_remove` run on the script thread like every other call and answer
`UNAVAILABLE` elsewhere. `map_style_add` reads the title's style table to check the parent, under
the fault guard.
