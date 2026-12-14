#include <vicehook/main.h>
#include <vise/compat/vicehook_host.hpp>
#include <vise/story_save_hold.hpp>
#include <vise_natives.hpp>
#include <vise_story.hpp>

#include <array>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <filesystem>
#include <string_view>
#include <thread>

namespace {

#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #expr); return 1; } } while (false)

using vise::core::NativeCallContext;
using vise::core::StorySaveHold;
namespace script = vise::natives::SCRIPT;
namespace vehicle = vise::natives::VEHICLE;

struct Native {
    uint64_t value = 0;
    uint64_t second_value = 0;
    uint32_t return_count = 1;
    unsigned calls = 0;
    bool fault = false;
    NativeCallContext last{};

    static vise_status_t invoke(void* user, NativeCallContext& call) noexcept
    {
        auto& self = *static_cast<Native*>(user);
        ++self.calls;
        self.last = call;
        if (self.fault)
            RaiseException(EXCEPTION_ACCESS_VIOLATION, 0, 0, nullptr);
        call.return_count = self.return_count;
        call.returns[0] = self.value;
        call.returns[1] = self.second_value;
        return VISE_OK;
    }
};

struct State {
    vise::core::NativeRegistry natives;
    std::atomic_uint wake_calls{0};
    StorySaveHold saves;
    int mission_flag = 0;
    uint32_t argc = 1;
    int autosave = 0;
    Native start{77};
    Native loaded{};
    Native exists{1};
    Native request{};
    Native release{};
    Native guid{};
    Native unpause{};
    Native terminate{};
    Native iterator{};
    Native next{};
    Native yes{1};
    Native slot{0xcafe};
    Native add{};
    Native remove{};
    Native graph_jump{1};
    Native graph_status{0x33EE17F7u, static_cast<uint64_t>(vise::story::FlowStatus::queued), 2};
    int phase = 0;
    const char* failure = nullptr;

    bool register_natives()
    {
        const std::pair<uint64_t, Native*> table[] = {
            {vise::natives::BUILTIN::START_NEW_SCRIPT_WITH_NAME_HASH, &start},
            {script::HAS_SCRIPT_WITH_NAME_HASH_LOADED, &loaded},
            {script::DOES_SCRIPT_WITH_NAME_HASH_EXIST, &exists},
            {script::_REQUEST_SCRIPT_WITH_NAME_HASH_ASYNC, &request},
            {script::SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &release},
            {script::_SET_PROGRAM_GUID_FOR_THREAD, &guid},
            {script::_SETUP_SCRIPT_THREAD_GUID_ACTIVE, &unpause},
            {script::TERMINATE_THREAD, &terminate},
            {script::SCRIPT_THREAD_ITERATOR_RESET, &iterator},
            {script::SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID, &next},
            {vise::natives::ENTITY::IS_ENTITY_A_VEHICLE, &yes},
            {vehicle::_GET_VEHICLE_MOD_ITEM_SLOT, &slot},
            {vehicle::_ADD_MOD_ITEM_TO_VEHICLE, &add},
            {vehicle::_REMOVE_MOD_ITEM_FROM_VEHICLE, &remove},
            {vise::story::flow_run_hash, &graph_jump},
            {vise::story::flow_status_hash, &graph_status},
        };
        for (auto [hash, handler] : table) {
            if (natives.register_native(hash, &Native::invoke, handler) != VISE_OK)
                return false;
        }
        return true;
    }
};

State* active = nullptr;

int exercise_flow_and_vehicle(State& state)
{
    char text[256]{};
    CHECK(flowRun("", text, sizeof(text)) == 1 &&
          std::string_view(text).find("free roam") != std::string_view::npos);
    CHECK(flowRun("active 1", nullptr, 0) == 1);
    CHECK(flowRun("active -1", text, 6) == 0 && text[5] == '\0');
    CHECK(flowRun("jump 33EE17F7", text, sizeof(text)) == 1 && state.graph_jump.calls == 1 &&
          state.graph_jump.last.args[0] == 0x33EE17F7u);
    CHECK(flowRun("ctl", text, sizeof(text)) == 1 &&
          std::string_view(text).find("queued 0x33EE17F7") != std::string_view::npos);
    CHECK(flowRun("jump 33EE17F7 timeout=20", text, sizeof(text)) == 0);
    CHECK(flowRun("pass 33EE17F7", text, sizeof(text)) == 0);
    CHECK(std::string_view(text).find("story graph runner unavailable") != std::string_view::npos);
    state.iterator.fault = true;
    CHECK(flowRun("active", text, sizeof(text)) == 0);
    state.iterator.fault = false;
    CHECK(flowRun("active", text, sizeof(text)) == 1);

    state.mission_flag = 1;
    CHECK(flowRun("launch introbankaccount", text, sizeof(text)) == 0);
    state.mission_flag = 0;
    CHECK(flowRun("launch introprison", text, sizeof(text)) == 0);
    CHECK(flowRun("launch 0xDEADBEEF", text, sizeof(text)) == 0);
    state.loaded.value = 1;
    CHECK(flowRun("launch introbankaccount", text, sizeof(text)) == 0);
    CHECK(state.start.calls == 0 && std::string_view(text).find("managed descriptor") != std::string_view::npos);
    state.argc = 0;
    state.loaded.value = 0;
    CHECK(flowRun("launch introbankaccount C931F0B2", text, sizeof(text)) == 1);
    CHECK(state.request.calls == 1 && state.request.last.args[1] == 0 && state.request.last.args[2] == 0);
    CHECK(flowRun("launch introbankaccount", text, sizeof(text)) == 0);

    uint32_t parts[]{0, 9};
    CHECK(getVehicleParts({1, 2}, parts, 1) == 2 && parts[0] == 0xaa && parts[1] == 9);
    CHECK(getVehicleParts({1, 2}, nullptr, 0) == 2);
    CHECK(getVehicleParts({}, parts, 2) == -1 && getVehicleParts({1, 2}, parts, -1) == -1);
    CHECK(addVehiclePart({1, 2}, 0xaa) == TRUE && removeVehiclePart({1, 2}, 0xaa) == TRUE);
    CHECK(state.add.calls == 1 && state.add.last.arg_count == 4 && state.add.last.args[2] == 0xaa);
    CHECK(state.remove.calls == 1 && state.remove.last.arg_count == 3);
    state.slot.value = 0;
    CHECK(addVehiclePart({1, 2}, 0xbaad) == FALSE && removeVehiclePart({1, 2}, 0xbaad) == FALSE);
    CHECK(state.add.calls == 1 && state.remove.calls == 1);
    blockGameKey('Z');

    CHECK(holdGameSaves(500) == 0);
    CHECK(state.saves.intercept(0) && state.saves.intercept(2));
    CHECK(holdGameSaves(500) == 5);
    dropHeldSaves(1);
    CHECK(holdGameSaves(0) == 4);
    CHECK(autosaveRunning() == 0);
    state.autosave = 1;
    CHECK(autosaveRunning() == 1);
    return 0;
}

void flow_script()
{
    auto& state = *active;
    if (exercise_flow_and_vehicle(state) != 0) {
        state.failure = "flow, parts, input or save bridge failed";
        return;
    }
    state.phase = 1;
    WAIT(0);
    char text[256]{};
    if (flowRun("status", text, sizeof(text)) != 1 ||
        std::string_view(text).find("Started mission") == std::string_view::npos)
        state.failure = "flow status did not show the completed launch";
    state.phase = 2;
}

int check_save_hold()
{
    StorySaveHold hold;
    using namespace std::chrono_literals;
    const auto now = StorySaveHold::Clock::now();
    CHECK(hold.hold(100, now) == UINT32_MAX);
    hold.enable(7);
    CHECK(hold.hold(100, now) == 0);
    CHECK(hold.intercept(0, now) && hold.intercept(1, now) && hold.intercept(2, now));
    hold.drop(2);
    std::array<unsigned, 3> tries{};
    const auto replay = [&tries](unsigned i) { return ++tries[i] == 2 && i == 0; };
    hold.tick(replay, now + 90ms);
    CHECK((tries == std::array<unsigned, 3>{0, 0, 0}));
    hold.tick(replay, now + 100ms);
    hold.tick(replay, now + 101ms);
    hold.tick(replay, now + 10s + 100ms);
    CHECK((tries == std::array<unsigned, 3>{2, 0, 2}));
    CHECK(hold.hold(0, now + 11s) == 0);
    return 0;
}

} // namespace

int test_vicehook_091()
{
    CHECK(check_save_hold() == 0);
    const HMODULE dll = GetModuleHandleW(L"ViceHook.dll");
    wchar_t file[MAX_PATH]{};
    CHECK(dll && GetModuleFileNameW(dll, file, MAX_PATH) > 0);
    constexpr const char* exports[] = {
        "scriptRegister", "scriptRegisterAdditionalThread", "scriptUnregister", "scriptWait",
        "nativeInit", "nativePush64", "nativeCall", "nativeExists", "keyboardHandlerRegister",
        "keyboardHandlerUnregister", "blockGameInput", "blockGameKey", "getPadState", "drawRect",
        "drawText", "createTexture", "drawImage", "showNotification", "spawnObject",
        "spawnVehicle", "spawnPed", "giveWeapon", "getVehicleParts", "addVehiclePart",
        "removeVehiclePart", "addStoryCash", "flowRun", "holdGameSaves", "dropHeldSaves",
        "autosaveRunning", "getGameVersion", "getGameBuildName", "gameStoryKnown", "getHookVersion",
        "logLine", "getGameBase", "getNativeCount", "getLayerName", "getLogPath", "getPatterns",
        "pluginsReload", "getPluginCount", "getPluginInfo", "getHookBuild", "getHookKey", "setHookKey",
        "requestPluginReload", "setPerfLog", "gameInView", "vise_compat_vicehook_init",
        "vise_compat_vicehook_shutdown", "vise_compat_vicehook_set_native_exists",
        "vise_compat_vicehook_get_stats", "vise_compat_vicehook_configure",
    };
    static_assert(std::size(exports) == 54);
    for (const char* name : exports)
        CHECK(GetProcAddress(dll, name) != nullptr);

    State state;
    CHECK(state.register_natives());
    state.saves.enable(7);
    vise::offline::Core core(nullptr, nullptr, true);
    core.set_native_registry(&state.natives);
    std::array<uint8_t, 64> image{};
    core.set_target_image(reinterpret_cast<uintptr_t>(image.data()), image.size(), 1794606036, "1.0.2.1");

    vise_vh_compat_services_v1 services{};
    services.size = sizeof(services);
    services.ctx = &state;
    services.layer = {"Offline fixture", 15};
    services.log_path = {"fixture/vise.log", 16};
    services.patterns = {"Offline patterns", 16};
    services.native_count = [](void* ctx) { return static_cast<int>(static_cast<State*>(ctx)->natives.count()); };
    services.wake_reload_worker = [](void* ctx) { ++static_cast<State*>(ctx)->wake_calls; };
    services.mission_flag = [](void* ctx) { return static_cast<State*>(ctx)->mission_flag; };
    services.script_entry = [](void* ctx, uint32_t, uint32_t* entry, uint32_t* argc) {
        *entry = 55;
        *argc = static_cast<State*>(ctx)->argc;
        return 1;
    };
    services.vehicle_parts = [](void*, uint64_t, uint64_t, uint32_t* out, int cap) {
        if (out && cap > 0)
            out[0] = 0xaa;
        if (out && cap > 1)
            out[1] = 0xbb;
        return 2;
    };
    services.hold_saves = [](void* ctx, uint32_t ms) { return static_cast<State*>(ctx)->saves.hold(ms); };
    services.drop_saves = [](void* ctx, uint32_t bits) { static_cast<State*>(ctx)->saves.drop(bits); };
    services.autosave_running = [](void* ctx) { return static_cast<State*>(ctx)->autosave; };

    vise::compat::ViceHookHostAttachment attachment(core);
    CHECK(attachment.attach_from_path(file, &services));
    {
        vise::offline::Core duplicate_core(nullptr, nullptr, true);
        vise::compat::ViceHookHostAttachment duplicate(duplicate_core);
        CHECK(!duplicate.attach_from_path(file));
    }
    const auto& control = attachment.control();
    char text[128]{};
    CHECK(flowRun("", text, sizeof(text)) == 0 &&
          std::string_view(text).find("script fiber") != std::string_view::npos);
    CHECK(gameStoryKnown() && getGameBuildName(text, sizeof(text)) == 19);
    CHECK(std::string_view(text) == "Xbox Series 1.0.2.1");
    CHECK(getNativeCount() == static_cast<int>(state.natives.count()));
    CHECK(getLayerName(text, 4) == 15 && std::string_view(text) == "Off");
    CHECK(getLogPath(text, sizeof(text)) == 16 && std::string_view(text) == "fixture/vise.log");
    CHECK(getPatterns(text, sizeof(text)) == 16 && std::string_view(text) == "Offline patterns");
    CHECK(getHookBuild(text, sizeof(text)) > 5 && std::string_view(text).starts_with("0.9.1"));

    control.record_plugin({"a.asi", 5}, 0);
    control.record_plugin({"b.asi", 5}, ERROR_MOD_NOT_FOUND);
    uint32_t error = 0;
    CHECK(getPluginCount() == 2 && getPluginInfo(1, text, 3, &error) == 5);
    CHECK(std::string_view(text) == "b." && error == ERROR_MOD_NOT_FOUND);
    CHECK(getPluginInfo(-1, text, sizeof(text), &error) == -1);
    CHECK(getPluginInfo(2, text, sizeof(text), &error) == -1);

    const int prior = getHookKey(VH_KEY_RELOAD);
    const int chosen = getHookKey(VH_KEY_CONSOLE) != VK_F12 ? VK_F12 : VK_F11;
    CHECK(getHookKey(-1) == -1 && getHookKey(VH_KEY_COUNT) == -1);
    CHECK(!setHookKey(VH_KEY_COUNT, 0) && !setHookKey(VH_KEY_RELOAD, VK_LBUTTON));
    CHECK(!setHookKey(VH_KEY_RELOAD, VK_GAMEPAD_A) && !setHookKey(VH_KEY_RELOAD, -1));
    CHECK(setHookKey(VH_KEY_RELOAD, chosen) && getHookKey(VH_KEY_RELOAD) == chosen);
    CHECK(!setHookKey(VH_KEY_CONSOLE, chosen));
    const auto ini = std::filesystem::path(file).parent_path() / L"ViceHook.ini";
    CHECK(GetPrivateProfileIntW(L"keys", L"reload_key", 0, ini.c_str()) == static_cast<UINT>(chosen));
    CHECK(control.key_blocked(static_cast<uint32_t>(chosen)) == 1);
    CHECK(core.dispatch_key(chosen, true, VISE_KEY_MOD_NONE) == VISE_OK);
    CHECK(core.dispatch_key(chosen, false, VISE_KEY_MOD_NONE) == VISE_OK);
    CHECK(state.wake_calls == 1 && control.take_reload() == 1);
    CHECK(setHookKey(VH_KEY_RELOAD, 0) && getHookKey(VH_KEY_RELOAD) == 0);
    CHECK(setHookKey(VH_KEY_RELOAD, prior));
    control.finish_reload();
    DWORD pid = 0;
    if (const HWND window = GetForegroundWindow())
        (void)GetWindowThreadProcessId(window, &pid);
    CHECK(gameInView() == (pid == GetCurrentProcessId()));
    setPerfLog(TRUE);
    setPerfLog(FALSE);

    for (unsigned round = 0; round < 4; ++round) {
        {
            std::array<std::jthread, 4> workers;
            for (auto& worker : workers) {
                worker = std::jthread([] {
                    for (int i = 0; i < 250; ++i) {
                        (void)getPluginInfo(0, nullptr, 0, nullptr);
                        (void)getHookBuild(nullptr, 0);
                        pluginsReload();
                        requestPluginReload();
                    }
                });
            }
        }
        CHECK(state.wake_calls == round + 2 && control.take_reload() == 1);
        requestPluginReload();
        CHECK(state.wake_calls == round + 2 && control.take_reload() == 0);
        control.finish_reload();
    }

    active = &state;
    scriptRegister(GetModuleHandleW(nullptr), flow_script);
    CHECK(core.dispatch(0.016) == VISE_OK && state.phase == 1 && !state.failure);
    CHECK(control.key_blocked('Z') == 1);
    state.loaded.value = 1;
    CHECK(core.dispatch(0.016) == VISE_OK && state.phase == 2 && !state.failure);
    CHECK(control.key_blocked('Z') == 0);
    CHECK(state.start.calls == 1 && state.start.last.args[1] == 0 && state.start.last.args[2] == 55);
    CHECK(state.release.calls == 1 && state.guid.calls == 1 && state.guid.last.args[0] == 77);
    CHECK(state.guid.last.args[2] == 0xC931F0B2 && state.unpause.calls == 1);
    scriptUnregister(GetModuleHandleW(nullptr));
    (void)core.dispatch(0.016);
    active = nullptr;

    control.clear_plugins();
    CHECK(getPluginCount() == 0);
    core.clear_target_image();
    CHECK(!gameStoryKnown() && getGameBuildName(text, sizeof(text)) == 0 && text[0] == '\0');
    attachment.detach();
    CHECK(holdGameSaves(0) == UINT32_MAX && autosaveRunning() == -1);
    return 0;
}
