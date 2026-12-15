#pragma once

#include <vise.h>

#include <cstdint>
#include <filesystem>
#include <string>
#include <string_view>

namespace vise::core {

// When script ticks run inside the game (the script-thread hook).
//   frame: once per game frame, at whatever rate the game runs.
//   fixed: at tick_hz, as before game_tick existed.
// tick_hz always sets the worker-thread loop of hosts without the hook, and
// the hook's rate while it looks for the game's gameplay script thread.
enum class GameTick : uint8_t {
    frame,
    fixed,
};

inline constexpr uint32_t text_label_default_overrides = 256u;
inline constexpr uint32_t text_label_min_overrides = 1u;
inline constexpr uint32_t text_label_max_overrides_upper = 1024u;
inline constexpr uint32_t text_label_default_store_kib = 256u;
inline constexpr uint32_t text_label_min_store_kib = 64u;
inline constexpr uint32_t text_label_max_store_kib = 1024u;

struct CoreConfig {
    uint32_t tick_hz = 60;
    GameTick game_tick = GameTick::frame;
    uint32_t poll_interval_ms = 25;
    vise_log_level_t min_log_level = VISE_LOG_INFO;
    bool enable_luau_watch = true;
    bool enable_plugin_watch = false;
    bool enable_overlay = true;
    // Set false in vise.ini to disable hooking xgameruntime.dll story-save blobs
    // (workaround for runners whose save subsystem rejects external runtime hooks).
    bool enable_save_blob = true;
    // For debugging plugins: stop the game's own 30 s hang check (see
    // vise/game_watchdog.hpp), so a breakpoint does not end the game.
    bool stop_game_watchdog = false;
    uint32_t text_label_max_overrides = text_label_default_overrides;
    uint32_t text_label_store_kib = text_label_default_store_kib;
    std::string profiles_dir = "profiles";
    std::string plugins_dir = "plugins";
    std::string scripts_dir = "scripts";
};

struct CoreConfigResult {
    bool ok = true;
    bool file_found = false;
    CoreConfig config{};
    std::string error;
};

CoreConfigResult parse_core_config(std::string_view ini_text);
CoreConfigResult load_core_config_file(const std::filesystem::path& path);

} // namespace vise::core
