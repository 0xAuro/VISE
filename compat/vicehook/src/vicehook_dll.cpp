#define VICEHOOK_BUILDING 1

#include <vicehook/main.h>
#include <vise/compat/vicehook_bridge.h>
#include <vise/cash.hpp>
#include <vise/ped_spawn.hpp>
#include <vise/vehicle_create.hpp>

#include "compat_overlay.hpp"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <vector>

namespace {

constexpr uint32_t kCompatHookVersion = 0x000600u;
constexpr uint32_t kWalletPathset = 0x96F2DE61u;
constexpr int64_t kStoryCashDelta = 250000;

struct NativeStage {
    uint64_t hash = 0u;
    uint32_t arg_count = 0u;
    std::array<uint64_t, VISE_NATIVE_MAX_ARGS> args{};
    std::array<uint64_t, 16> returns{};
};

thread_local NativeStage g_tls_stage{};

struct ScriptRecord {
    HMODULE module = nullptr;
    void (*entry)(void) = nullptr;
    vise_handle_t fiber_handle{};
    bool pending_spawn = true;
    bool unregister_requested = false;
};

#if defined(_WIN32)
struct XInputGamepadLayout {
    WORD wButtons;
    BYTE bLeftTrigger;
    BYTE bRightTrigger;
    SHORT sThumbLX;
    SHORT sThumbLY;
    SHORT sThumbRX;
    SHORT sThumbRY;
};

struct XInputStateLayout {
    DWORD dwPacketNumber;
    XInputGamepadLayout Gamepad;
};

using XInputGetStateFn = DWORD(WINAPI*)(DWORD dwUserIndex, XInputStateLayout* pState);
#endif

struct ViceHookRuntime {
    std::mutex mutex;
    const vise_host_api_v1* host = nullptr;
    vise_handle_t tick_handle{};
    vise_handle_t hud_handle{};
    vise_handle_t key_handle{};
    vise_compat_native_exists_fn native_exists_fn = nullptr;
    void* native_exists_ctx = nullptr;
    std::vector<std::unique_ptr<ScriptRecord>> scripts;
    std::vector<KeyboardHandler> key_handlers;
    std::array<bool, 256> key_down_state{};
    std::atomic<uint32_t> input_block_flags{0u};
    vise::compat::CompatOverlayState overlay{};
    std::filesystem::path self_dir;
};

ViceHookRuntime& runtime() noexcept
{
    static ViceHookRuntime instance;
    return instance;
}

uint32_t f32_to_bits(float value) noexcept
{
    uint32_t bits = 0u;
    std::memcpy(&bits, &value, sizeof(bits));
    return bits;
}

bool is_extended_vk(uint32_t vk) noexcept
{
#if defined(_WIN32)
    switch (vk) {
    case VK_INSERT:
    case VK_DELETE:
    case VK_HOME:
    case VK_END:
    case VK_PRIOR:
    case VK_NEXT:
    case VK_LEFT:
    case VK_UP:
    case VK_RIGHT:
    case VK_DOWN:
    case VK_DIVIDE:
    case VK_RCONTROL:
    case VK_RMENU:
    case VK_NUMLOCK:
        return true;
    default:
        return false;
    }
#else
    (void)vk;
    return false;
#endif
}

void VISE_CALL script_fiber_trampoline(void* user) noexcept
{
    auto* record = static_cast<ScriptRecord*>(user);
    if (!record || !record->entry)
        return;
    record->entry();
}

void VISE_CALL bridge_tick(void* /*user*/, double /*dt_seconds*/) noexcept
{
    auto& rt = runtime();
    rt.overlay.commit_frame();
    rt.input_block_flags.store(0u, std::memory_order_release);

    const vise_host_api_v1* host = nullptr;
    std::vector<vise_handle_t> to_cancel;
    std::vector<ScriptRecord*> to_spawn;
    {
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
        if (!host)
            return;

        for (auto it = rt.scripts.begin(); it != rt.scripts.end();) {
            auto& rec = *it;
            if (rec->unregister_requested) {
                if (vise_handle_valid(rec->fiber_handle))
                    to_cancel.push_back(rec->fiber_handle);
                it = rt.scripts.erase(it);
            } else {
                if (rec->pending_spawn && rec->entry)
                    to_spawn.push_back(rec.get());
                ++it;
            }
        }
    }

    for (const auto handle : to_cancel) {
        if (host->unregister_script)
            (void)host->unregister_script(host->ctx, handle);
    }

    for (auto* rec : to_spawn) {
        vise_handle_t handle{};
        if (host->register_script &&
            host->register_script(host->ctx, &script_fiber_trampoline, rec, &handle) == VISE_OK) {
            std::scoped_lock lock(rt.mutex);
            rec->fiber_handle = handle;
            rec->pending_spawn = false;
        }
    }
}

void VISE_CALL bridge_hud(void* /*user*/, const vise_draw_api_v1* draw) noexcept
{
    runtime().overlay.render(draw);
}

void VISE_CALL bridge_key(void* /*user*/, uint32_t vk_code, int32_t down,
                          uint32_t modifiers) noexcept
{
    auto& rt = runtime();
    std::vector<KeyboardHandler> handlers;
    bool was_down = false;
    {
        std::scoped_lock lock(rt.mutex);
        if (vk_code < rt.key_down_state.size()) {
            was_down = rt.key_down_state[vk_code];
            rt.key_down_state[vk_code] = (down != 0);
        }
        handlers = rt.key_handlers;
    }

    if (handlers.empty())
        return;

    const DWORD key = static_cast<DWORD>(vk_code);
    const WORD repeats = 1u;
#if defined(_WIN32)
    const BYTE scan_code = static_cast<BYTE>(MapVirtualKeyW(vk_code, MAPVK_VK_TO_VSC) & 0xFFu);
#else
    const BYTE scan_code = 0u;
#endif
    const BOOL is_extended = is_extended_vk(vk_code) ? TRUE : FALSE;
    const BOOL is_with_alt = (modifiers & VISE_KEY_MOD_ALT) != 0u ? TRUE : FALSE;
    const BOOL was_down_before =
        (was_down || (modifiers & VISE_KEY_MOD_REPEAT) != 0u) ? TRUE : FALSE;
    const BOOL is_up_now = (down == 0) ? TRUE : FALSE;

    for (auto handler : handlers) {
        if (handler)
            handler(key, repeats, scan_code, is_extended, is_with_alt, was_down_before, is_up_now);
    }
}

void log_to_host(vise_log_level_t level, std::string_view text) noexcept
{
    auto& rt = runtime();
    const vise_host_api_v1* host = nullptr;
    {
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->log || text.empty())
        return;
    host->log(host->ctx, level, {text.data(), text.size()});
}

} // namespace

#if defined(_WIN32)
BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID /*reserved*/)
{
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(instance);
        wchar_t path_buf[MAX_PATH * 2]{};
        const DWORD len = GetModuleFileNameW(instance, path_buf,
                                             static_cast<DWORD>(std::size(path_buf)));
        if (len > 0 && len < std::size(path_buf)) {
            try {
                runtime().self_dir = std::filesystem::path(path_buf, path_buf + len).parent_path();
            } catch (...) {
            }
        }
    }
    return TRUE;
}
#endif

// --- VISE host binding exports ---

extern "C" {

VISE_PLUGIN_EXPORT vise_status_t VISE_CALL vise_compat_vicehook_init(
    const vise_host_api_v1* host,
    vise_plugin_info_v1* info)
{
    if (!host || !info || !vise_host_compatible(host))
        return VISE_ERR_ABI_MISMATCH;

    static constexpr char kName[] = "vise-compat-vicehook";
    static constexpr char kVersion[] = "0.6.0-compat";
    static constexpr char kAuthor[] = "VISE";

    info->size = sizeof(vise_plugin_info_v1);
    info->abi_major = VISE_ABI_MAJOR;
    info->abi_minor = VISE_ABI_MINOR;
    info->name = {kName, sizeof(kName) - 1u};
    info->version = {kVersion, sizeof(kVersion) - 1u};
    info->author = {kAuthor, sizeof(kAuthor) - 1u};

    auto& rt = runtime();
    vise_handle_t tick_h{};
    vise_handle_t hud_h{};
    vise_handle_t key_h{};

    if (host->register_tick(host->ctx, &bridge_tick, nullptr, &tick_h) != VISE_OK)
        return VISE_ERR_INTERNAL;
    if (host->register_hud)
        (void)host->register_hud(host->ctx, &bridge_hud, nullptr, &hud_h);
    if (host->register_key)
        (void)host->register_key(host->ctx, &bridge_key, nullptr, &key_h);

    std::scoped_lock lock(rt.mutex);
    rt.host = host;
    rt.tick_handle = tick_h;
    rt.hud_handle = hud_h;
    rt.key_handle = key_h;
    for (auto& rec : rt.scripts) {
        if (!rec->unregister_requested) {
            rec->fiber_handle = {};
            rec->pending_spawn = true;
        }
    }
    return VISE_OK;
}

VISE_PLUGIN_EXPORT void VISE_CALL vise_compat_vicehook_shutdown(const vise_host_api_v1* /*host*/)
{
    auto& rt = runtime();
    std::scoped_lock lock(rt.mutex);
    rt.host = nullptr;
    rt.tick_handle = {};
    rt.hud_handle = {};
    rt.key_handle = {};
    for (auto& rec : rt.scripts) {
        rec->fiber_handle = {};
        rec->pending_spawn = true;
    }
    rt.input_block_flags.store(0u, std::memory_order_release);
    rt.overlay.clear_all();
    rt.key_down_state.fill(false);
}

VISE_PLUGIN_EXPORT void VISE_CALL vise_compat_vicehook_set_native_exists(
    vise_compat_native_exists_fn fn,
    void* ctx)
{
    auto& rt = runtime();
    std::scoped_lock lock(rt.mutex);
    rt.native_exists_fn = fn;
    rt.native_exists_ctx = ctx;
}

VISE_PLUGIN_EXPORT int VISE_CALL vise_compat_vicehook_get_stats(
    vise_vh_compat_stats_v1* out_stats)
{
    if (!out_stats || out_stats->size < sizeof(vise_vh_compat_stats_v1))
        return 0;

    auto& rt = runtime();
    uint32_t active = 0u;
    uint32_t pending = 0u;
    uint32_t handlers = 0u;
    bool attached = false;
    {
        std::scoped_lock lock(rt.mutex);
        attached = (rt.host != nullptr);
        for (const auto& rec : rt.scripts) {
            if (rec->unregister_requested)
                continue;
            if (rec->pending_spawn)
                ++pending;
            else
                ++active;
        }
        handlers = static_cast<uint32_t>(rt.key_handlers.size());
    }

    const auto ov = rt.overlay.stats();
    out_stats->size = sizeof(vise_vh_compat_stats_v1);
    out_stats->host_attached = attached ? 1u : 0u;
    out_stats->active_scripts = active;
    out_stats->pending_scripts = pending;
    out_stats->keyboard_handlers = handlers;
    out_stats->input_block_flags = rt.input_block_flags.load(std::memory_order_acquire);
    out_stats->overlay_commands =
        static_cast<uint32_t>(ov.published_commands != 0u ? ov.published_commands : ov.pending_commands);
    out_stats->active_notifications = static_cast<uint32_t>(ov.active_notifications);
    out_stats->loaded_textures = static_cast<uint32_t>(ov.loaded_textures);
    return 1;
}

} // extern "C"

// --- ViceHook.dll Public C ABI Exports ---

VH_API void scriptRegister(HMODULE module, void (*main)(void))
{
    if (!module || !main)
        return;
    auto& rt = runtime();
    std::scoped_lock lock(rt.mutex);
    try {
        auto rec = std::make_unique<ScriptRecord>();
        rec->module = module;
        rec->entry = main;
        rec->pending_spawn = true;
        rec->unregister_requested = false;
        rt.scripts.push_back(std::move(rec));
    } catch (...) {
    }
}

VH_API void scriptRegisterAdditionalThread(HMODULE module, void (*main)(void))
{
    scriptRegister(module, main);
}

VH_API void scriptUnregister(HMODULE module)
{
    if (!module)
        return;
    auto& rt = runtime();
    std::scoped_lock lock(rt.mutex);
    for (auto it = rt.scripts.begin(); it != rt.scripts.end();) {
        if ((*it)->module == module) {
            if (!rt.host || (*it)->pending_spawn || !vise_handle_valid((*it)->fiber_handle)) {
                it = rt.scripts.erase(it);
            } else {
                (*it)->unregister_requested = true;
                ++it;
            }
        } else {
            ++it;
        }
    }
}

VH_API void scriptWait(DWORD ms)
{
    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->script_wait)
        return;
    if (ms == 0u) {
        (void)host->script_wait(host->ctx, 0.0);
        return;
    }
    DWORD remaining = ms;
    while (remaining > 0u) {
        const DWORD slice = remaining > 60000u ? 60000u : remaining;
        if (host->script_wait(host->ctx, static_cast<double>(slice)) != VISE_OK)
            break;
        remaining -= slice;
    }
}

VH_API void nativeInit(uint64_t id)
{
    g_tls_stage.hash = id;
    g_tls_stage.arg_count = 0u;
    g_tls_stage.returns.fill(0u);
}

VH_API void nativePush64(uint64_t cell)
{
    if (g_tls_stage.arg_count < VISE_NATIVE_MAX_ARGS)
        g_tls_stage.args[g_tls_stage.arg_count++] = cell;
}

VH_API uint64_t* nativeCall(void)
{
    g_tls_stage.returns.fill(0u);
    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->invoke_native || g_tls_stage.hash == 0u)
        return g_tls_stage.returns.data();

    vise_native_ctx_v1 call{};
    call.size = sizeof(call);
    call.arg_count = g_tls_stage.arg_count;
    for (uint32_t i = 0; i < call.arg_count; ++i)
        call.args[i] = g_tls_stage.args[i];

    if (host->invoke_native(host->ctx, g_tls_stage.hash, &call) == VISE_OK) {
        const uint32_t count = std::min<uint32_t>(call.return_count, VISE_NATIVE_MAX_RETURNS);
        for (uint32_t i = 0; i < count; ++i)
            g_tls_stage.returns[i] = call.returns[i];
    }
    return g_tls_stage.returns.data();
}

VH_API BOOL nativeExists(uint64_t id)
{
    if (id == 0u)
        return FALSE;
    vise_compat_native_exists_fn fn = nullptr;
    void* ctx = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        fn = rt.native_exists_fn;
        ctx = rt.native_exists_ctx;
    }
    if (!fn)
        return FALSE;
    return fn(ctx, id) != 0 ? TRUE : FALSE;
}

VH_API void keyboardHandlerRegister(KeyboardHandler handler)
{
    if (!handler)
        return;
    auto& rt = runtime();
    std::scoped_lock lock(rt.mutex);
    if (std::find(rt.key_handlers.begin(), rt.key_handlers.end(), handler) != rt.key_handlers.end())
        return;
    try {
        rt.key_handlers.push_back(handler);
    } catch (...) {
    }
}

VH_API void keyboardHandlerUnregister(KeyboardHandler handler)
{
    if (!handler)
        return;
    auto& rt = runtime();
    std::scoped_lock lock(rt.mutex);
    std::erase(rt.key_handlers, handler);
}

VH_API void blockGameInput(uint32_t what)
{
    runtime().input_block_flags.fetch_or(what & (VH_BLOCK_KEYBOARD | VH_BLOCK_PAD_NAV),
                                         std::memory_order_acq_rel);
}

VH_API BOOL getPadState(VhPad* out)
{
    if (!out)
        return FALSE;
    std::memset(out, 0, sizeof(*out));

#if defined(_WIN32)
    static const wchar_t* const kModules[] = {
        L"xinput1_4.dll",
        L"xinput1_3.dll",
        L"xinput9_1_0.dll",
    };
    XInputGetStateFn get_state = nullptr;
    for (const wchar_t* name : kModules) {
        if (HMODULE mod = GetModuleHandleW(name)) {
            get_state = reinterpret_cast<XInputGetStateFn>(GetProcAddress(mod, "XInputGetState"));
            if (get_state)
                break;
        }
    }
    if (!get_state)
        return FALSE;

    bool any_connected = false;
    int lx = 0, ly = 0, rx = 0, ry = 0;
    for (DWORD idx = 0; idx < 4u; ++idx) {
        XInputStateLayout state{};
        if (get_state(idx, &state) != ERROR_SUCCESS)
            continue;
        any_connected = true;
        out->buttons |= state.Gamepad.wButtons;
        if (state.Gamepad.bLeftTrigger > out->leftTrigger)
            out->leftTrigger = state.Gamepad.bLeftTrigger;
        if (state.Gamepad.bRightTrigger > out->rightTrigger)
            out->rightTrigger = state.Gamepad.bRightTrigger;
        if (std::abs(static_cast<int>(state.Gamepad.sThumbLX)) > std::abs(lx))
            lx = state.Gamepad.sThumbLX;
        if (std::abs(static_cast<int>(state.Gamepad.sThumbLY)) > std::abs(ly))
            ly = state.Gamepad.sThumbLY;
        if (std::abs(static_cast<int>(state.Gamepad.sThumbRX)) > std::abs(rx))
            rx = state.Gamepad.sThumbRX;
        if (std::abs(static_cast<int>(state.Gamepad.sThumbRY)) > std::abs(ry))
            ry = state.Gamepad.sThumbRY;
    }
    if (!any_connected)
        return FALSE;
    out->thumbLX = static_cast<SHORT>(lx);
    out->thumbLY = static_cast<SHORT>(ly);
    out->thumbRX = static_cast<SHORT>(rx);
    out->thumbRY = static_cast<SHORT>(ry);
    return TRUE;
#else
    return FALSE;
#endif
}

VH_API void drawRect(float x, float y, float w, float h, uint32_t rgba)
{
    runtime().overlay.add_rect(x, y, w, h, rgba);
}

VH_API void drawText(const char* utf8, float x, float y, float size, uint32_t rgba, int align)
{
    if (!utf8)
        return;
    runtime().overlay.add_text(utf8, x, y, size, rgba, static_cast<int32_t>(align));
}

VH_API int createTexture(const char* utf8Path)
{
    if (!utf8Path || utf8Path[0] == '\0')
        return -1;
    auto& rt = runtime();
    const uint32_t id = rt.overlay.register_texture(nullptr, rt.self_dir, utf8Path);
    return id == 0u ? -1 : static_cast<int>(id);
}

VH_API void drawImage(int texture, float x, float y, float w, float h, float opacity)
{
    if (texture <= 0 || !std::isfinite(opacity) || opacity <= 0.0f)
        return;
    const float clamped = std::clamp(opacity, 0.0f, 1.0f);
    const uint32_t alpha = static_cast<uint32_t>(std::lround(clamped * 255.0f)) & 0xFFu;
    const uint32_t rgba = 0xFFFFFF00u | alpha;
    (void)runtime().overlay.add_image(static_cast<uint32_t>(texture), x, y, w, h, rgba);
}

VH_API void showNotification(const char* utf8)
{
    if (!utf8 || utf8[0] == '\0')
        return;
    runtime().overlay.push_notification(utf8, 4500);
    try {
        log_to_host(VISE_LOG_INFO, std::string("[ViceHook notify] ") + utf8);
    } catch (...) {
    }
}

VH_API BOOL spawnObject(uint64_t modelKey, Vector3 pos, Object* out)
{
    if (out)
        *out = Entity{};
    if (modelKey == 0u || !std::isfinite(pos.x) || !std::isfinite(pos.y) || !std::isfinite(pos.z))
        return FALSE;

    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->resolve_native_name || !host->invoke_native)
        return FALSE;

    static constexpr char kNativeName[] = "OBJECT::CREATE_OBJECT";
    uint64_t hash = 0u;
    if (host->resolve_native_name(host->ctx, {kNativeName, sizeof(kNativeName) - 1u}, &hash) !=
            VISE_OK ||
        hash == 0u) {
        return FALSE;
    }

    vise_native_ctx_v1 call{};
    call.size = sizeof(call);
    call.arg_count = 4u;
    call.args[0] = modelKey;
    call.args[1] = static_cast<uint64_t>(f32_to_bits(pos.x)) |
                   (static_cast<uint64_t>(f32_to_bits(pos.y)) << 32u);
    call.args[2] = static_cast<uint64_t>(f32_to_bits(pos.z));
    call.args[3] = 1ull;
    if (host->invoke_native(host->ctx, hash, &call) != VISE_OK)
        return FALSE;

    if (call.return_count >= 2u && (call.returns[0] != 0u || call.returns[1] != 0u)) {
        if (out)
            *out = Entity{call.returns[0], call.returns[1]};
        return TRUE;
    }
    return FALSE;
}

VH_API BOOL spawnVehicle(uint64_t modelKey, Vector3 pos, float heading, Vehicle* out)
{
    if (out)
        *out = Entity{};
    if (modelKey == 0u || !std::isfinite(pos.x) || !std::isfinite(pos.y) ||
        !std::isfinite(pos.z) || !std::isfinite(heading)) {
        return FALSE;
    }

    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->invoke_native)
        return FALSE;

    vise_native_ctx_v1 call{};
    call.size = sizeof(call);
    call.arg_count = vise::core::vehicle_create_native_args;
    call.args[0] = modelKey;
    call.args[1] = static_cast<uint64_t>(f32_to_bits(pos.x)) |
                   (static_cast<uint64_t>(f32_to_bits(pos.y)) << 32u);
    call.args[2] = static_cast<uint64_t>(f32_to_bits(pos.z));
    call.args[3] = static_cast<uint64_t>(f32_to_bits(heading));

    if (host->invoke_native(host->ctx, vise::core::vehicle_create_native_hash, &call) != VISE_OK)
        return FALSE;

    const int32_t rc = static_cast<int32_t>(static_cast<uint32_t>(call.returns[0]));
    if (rc <= 0)
        return FALSE;
    if (out && call.return_count >= 2u)
        *out = Entity{call.returns[0], call.returns[1]};
    return TRUE;
}

VH_API BOOL spawnPed(uint64_t modelKey, Vector3 pos, float heading, Ped* out)
{
    if (out)
        *out = Entity{};
    if (modelKey == 0u || !std::isfinite(pos.x) || !std::isfinite(pos.y) ||
        !std::isfinite(pos.z) || !std::isfinite(heading)) {
        return FALSE;
    }

    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->invoke_native)
        return FALSE;

    vise_native_ctx_v1 call{};
    call.size = sizeof(call);
    call.arg_count = vise::core::ped_spawn_native_args;
    call.args[0] = modelKey;
    call.args[1] = static_cast<uint64_t>(f32_to_bits(pos.x)) |
                   (static_cast<uint64_t>(f32_to_bits(pos.y)) << 32u);
    call.args[2] = static_cast<uint64_t>(f32_to_bits(pos.z));
    call.args[3] = static_cast<uint64_t>(f32_to_bits(heading));

    if (host->invoke_native(host->ctx, vise::core::ped_spawn_native_hash, &call) != VISE_OK)
        return FALSE;
    if (call.returns[0] == 0u)
        return FALSE;
    if (out && call.return_count >= 2u)
        *out = Entity{call.returns[0], call.returns[1]};
    return TRUE;
}

VH_API BOOL giveWeapon(Ped ped, uint32_t weaponKey)
{
    if (!ped.valid() || weaponKey == 0u)
        return FALSE;

    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->resolve_native_name || !host->invoke_native)
        return FALSE;

    static constexpr char kNativeName[] = "WEAPON::GIVE_WEAPON_TO_PED";
    uint64_t hash = 0u;
    if (host->resolve_native_name(host->ctx, {kNativeName, sizeof(kNativeName) - 1u}, &hash) !=
            VISE_OK ||
        hash == 0u) {
        return FALSE;
    }

    vise_native_ctx_v1 call{};
    call.size = sizeof(call);
    call.arg_count = 5u;
    call.args[0] = ped.a;
    call.args[1] = ped.b;
    call.args[2] = weaponKey;
    call.args[3] = 250u;
    call.args[4] = 1u;
    return host->invoke_native(host->ctx, hash, &call) == VISE_OK ? TRUE : FALSE;
}

VH_API BOOL addStoryCash(void)
{
    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->invoke_native)
        return FALSE;

    vise_native_ctx_v1 call{};
    call.size = sizeof(call);
    call.arg_count = vise::core::cash_native_args;
    call.args[0] = kWalletPathset;
    call.args[1] = static_cast<uint64_t>(kStoryCashDelta);
    if (host->invoke_native(host->ctx, vise::core::cash_native_hash, &call) != VISE_OK)
        return FALSE;
    return static_cast<int64_t>(call.returns[0]) >= 0 ? TRUE : FALSE;
}

VH_API int flowRun(const char* /*line*/, char* out, int cap)
{
    if (out && cap > 0) {
        static constexpr char kMsg[] = "flowRun is unavailable in the VISE ViceHook compat bridge";
        const std::size_t copy_len =
            std::min<std::size_t>(sizeof(kMsg) - 1u, static_cast<std::size_t>(cap - 1));
        std::memcpy(out, kMsg, copy_len);
        out[copy_len] = '\0';
    }
    return 0;
}

VH_API uint32_t getGameVersion(void)
{
    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->target_image)
        return 0u;
    vise_target_image_info_v1 info{};
    info.size = sizeof(info);
    if (host->target_image(host->ctx, &info) != VISE_OK)
        return 0u;
    return info.coff_timestamp;
}

VH_API uint32_t getHookVersion(void)
{
    return kCompatHookVersion;
}

VH_API void logLine(const char* utf8)
{
    if (!utf8)
        return;
    try {
        log_to_host(VISE_LOG_INFO, std::string("[ViceHook] ") + utf8);
    } catch (...) {
    }
}

VH_API void* getGameBase(void)
{
    const vise_host_api_v1* host = nullptr;
    {
        auto& rt = runtime();
        std::scoped_lock lock(rt.mutex);
        host = rt.host;
    }
    if (!host || !host->target_image)
        return nullptr;
    vise_target_image_info_v1 info{};
    info.size = sizeof(info);
    if (host->target_image(host->ctx, &info) != VISE_OK || info.base_address == 0u)
        return nullptr;
    return reinterpret_cast<void*>(static_cast<uintptr_t>(info.base_address));
}
