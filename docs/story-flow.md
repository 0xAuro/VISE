# Story Flow and model-change save protection

In VISE Menu, open **World & Time > Mission Replay / Stage Launcher**. Search all 266 flow nodes or browse Chapters 1–5 by category. The 220 named nodes use the titles from [ViceHook v0.9.1](https://github.com/0x000NULL/vicehook/blob/v0.9.1/menu/storylist.h). The other 46 are shown by hash. All 266 IDs were matched against the node table in the Xbox Series 1.0.2.1 story graph, extracted from `pack/story000/story000.rpf/98b264c880a63667.rpf/a47ff4c987bc8103.zmt`. The decoded asset SHA-256 is `3444ab4f66c5535ad73f7ec1073d9f4f48bb85845b0c81564f0487907d091156`.

**Run Story Flow** asks the game's story controller to advance the current story to the selected node. Use a separate save slot to keep your current progress. The controller may launch a mission on its own or leave it available through a story prompt. The 105 script records, stage hashes, start warps and test tiers are available in **Script Stage Catalog**. Direct stage jumps require the game's managed launch descriptor. See [the 1.0.2.1 stage tables](re-deep/stage-tables-1.0.2.1.md) and [launch research](re-deep/script-engine-and-mission-starts-1.0.2.1.md).

Scripts can use these functions.

- `vise.story.list_missions()` reads node hashes, optional titles and content IDs, chapters, categories, and self-start indicators.
- `vise.story.run_flow(hash_or_name)` queues a jump during a tick. Use the node hash for titles or IDs that match several nodes.
- `vise.story.flow_status()` polls the latest request. A successful queue returns before the game processes the jump.
- `vise.story.is_mission_active()` queries the game mission flag and any in-progress VISE flow jump.

The corresponding built-in natives are `VISE::_FLOW_RUN` (`u32->b`), `VISE::_FLOW_STATUS` (`->u32,i32`) and `VISE::_IS_MISSION_ACTIVE` (`->b`). Flow status returns the node and an enum value from [the C++ SDK header](../sdk/include/vise_story.hpp). The flow path requires the 1.0.2.1 story VM, a ready controller, free roam and a 30-second cooldown after mission teardown.

**Save Protection** is on by default and persists across sessions. When Model Changer puts you in an NPC ped, the banner stays on screen until you return to your original protagonist. Choose **Restore Original Protagonist** from the Wardrobe & Model Changer hub before using the pause-menu save. With protection enabled, the menu refuses a new model swap during a detected save and updates the banner if VISE observes a story save submission during the disguise. The storage monitor observes submissions after the game captures the save data. An autosave can still capture the disguise, so restore your protagonist when you are ready to save.

Source license is included in [the ViceHook MIT notice](licenses/vicehook.txt).
