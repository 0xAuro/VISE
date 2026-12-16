#include "anim_player.hpp"
#include "../../../core/src/story_flow_layout.hpp"
#include "mission_replay.hpp"
#include "protagonist_stats.hpp"
#include "scenario_catalog.hpp"

#include <vise_story.hpp>

#if defined(VISE_TEST_STORY_CORE)
#include <vise/story_flow.hpp>
#include <windows.h>
#include <intrin.h>
#include <cstring>
#include <span>
#include <vector>
#endif

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <limits>
#include <string>
#include <unordered_set>

namespace {

int g_failures = 0;

void check(bool cond, const char* expr, int line) {
    if (!cond) {
        std::fprintf(stderr, "[FAIL] missions_anims_stats_tests.cpp:%d: %s\n", line, expr);
        ++g_failures;
    }
}

#define CHECK(expr) check(static_cast<bool>(expr), #expr, __LINE__)

void test_story_flow_layout() {
    using namespace vise::core::story_flow_layout;
    static_assert(flag_setter_rva == 0x03E95DE0u && script_call_rva == 0x03DE1F10u);
    static_assert(new_object_rva == 0x007CD470u && tls_index_rva == 0x06E08B2Cu);
    const uint8_t setter[]{0x38,0x0D,0x52,0xB0,0xFA,0x05,0x74,0x06,0x88,0x0D,0x4A,0xB0,0xFA,0x05,0xC3};
    CHECK(mission_setter_matches(setter));
    CHECK(flag_setter_rva + 6u + 0x05FAB052u == 0x09E40E38u);
    std::array<uint8_t, 46> vm{
        0x41,0x57,0x41,0x56,0x41,0x54,0x56,0x57,0x55,0x53,0x48,0x83,0xEC,0x30,
        0x48,0x8B,0x41,0x08,0x48,0x89,0xCE,0x65,0x48,0x8B,0x0C,0x25,0x58,0x00,0x00,0x00,
        0x4C,0x89,0xCB,0x44,0x89,0xC5,0x49,0x89,0xD6,0x44,0x8B,0xB8,0x48,0x03,0x00,0x00};
    CHECK(vm_call_matches(vm.data()));
    const uint8_t loader_thunk[]{0xE8,0x11,0x22,0x33,0x44,0x0F,0x1F,0x40,0x00};
    std::copy(std::begin(loader_thunk), std::end(loader_thunk), vm.begin() + 21);
    CHECK(vm_call_matches(vm.data()));
    vm[30] = 0x90;
    CHECK(!vm_call_matches(vm.data()));

    const uint8_t allocator[]{0x56,0x57,0x53,0x48,0x83,0xEC,0x30,0x48,0x8D,0x5C,0x24,0x28,
        0x48,0x89,0xCE,0x48,0x89,0xD7,0x48,0x89,0xD1,0x4C,0x8D,0x44,0x24,0x20};
    const uint8_t gc[]{0x48,0x8B,0x05,0xC1,0x0C,0x40,0x0A,0x48,0x89,0x1E,0x48,0x8D,0x88,
        0xFF,0xFF,0x1F,0x00,0x48,0x39,0xD8,0x0F,0x96,0xC0,0x48,0x39,0xD9,0x0F,0x93,0xC1,
        0x20,0xC1,0x80,0xF9,0x01,0x75,0x27,0x48,0x2B,0x35,0x0D,0x0D,0x40,0x0A};
    CHECK(allocator_matches(allocator) && gc_check_matches(gc));
    CHECK(new_object_rva + gc_check_offset + 7u + 0x0A400CC1u == young_heap_rva);
    CHECK(new_object_rva + gc_check_offset + 43u + 0x0A400D0Du == old_heap_rva);

    // SDL and the runner can occupy earlier TLS slots. Only a block whose
    // current interpreter matches the detour argument may dispatch the jump.
    constexpr uintptr_t story_thread = 0x1234u;
    std::array<uintptr_t, 128> current{};
    current[0] = 0x5678u;
    current[31] = story_thread;
    const auto match = [&](uint32_t slot) { return current[slot] == story_thread ? slot + 1u : 0u; };
    CHECK(find_story_tls(31, match) == 32u);
    CHECK(find_story_tls(4, match) == 32u);
    CHECK(find_story_tls(128, match) == 32u);
    current[31] = 0;
    CHECK(find_story_tls(4, match) == 0u);

#if defined(VISE_TEST_STORY_CORE)
    // An image with the verified bytes can queue, but only when the script
    // hook exists. An unrelated interpreter visit must leave the request queued.
    auto* image = static_cast<uint8_t*>(VirtualAlloc(nullptr, 0x0B06D000u, MEM_RESERVE, PAGE_NOACCESS));
    CHECK(image != nullptr);
    if (!image) return;
    const auto seed = [&](uintptr_t offset, std::span<const uint8_t> bytes) {
        if (!VirtualAlloc(image + offset, bytes.size(), MEM_COMMIT, PAGE_READWRITE)) return false;
        std::memcpy(image + offset, bytes.data(), bytes.size());
        return true;
    };
    vm[30] = 0x4C;
    constexpr uint8_t zeroes[8]{};
    constexpr auto flag_rva = 0x09E40E38u;
    const bool ready = seed(flag_setter_rva, setter) && seed(script_call_rva, vm) &&
        seed(new_object_rva, allocator) && seed(new_object_rva + gc_check_offset, gc) &&
        seed(young_heap_rva, zeroes) && seed(old_heap_rva, zeroes) && seed(flag_rva, zeroes);
    CHECK(ready);
    if (ready) {
        vise::core::NativeRegistry worker;
        vise::core::StoryFlow worker_flow;
        worker_flow.install(reinterpret_cast<uintptr_t>(image), worker, false, nullptr);
        vise::core::NativeCallContext run{};
        run.push_i32(0x10BB0C98);
        CHECK(worker.invoke(vise::story::flow_run_hash, run) == VISE_ERR_UNAVAILABLE);
        CHECK(worker.contains(vise::story::save_write_count_hash));

        vise::core::NativeRegistry registry;
        vise::core::StoryFlow flow;
        flow.install(reinterpret_cast<uintptr_t>(image), registry, true, nullptr);
        vise::core::NativeCallContext active{};
        CHECK(registry.invoke(vise::story::mission_active_hash, active) == VISE_OK && active.returns[0] == 0u);
        image[flag_rva] = 1u;
        CHECK(registry.invoke(vise::story::mission_active_hash, active) == VISE_OK && active.returns[0] == 1u);
        // Start a new service to test a clean free-roam session.
        image[flag_rva] = 0u;
        vise::core::StoryFlow queued_flow;
        vise::core::NativeRegistry queued_registry;
        queued_flow.install(reinterpret_cast<uintptr_t>(image), queued_registry, true, nullptr);
        CHECK(queued_registry.invoke(vise::story::flow_run_hash, run) == VISE_OK && run.returns[0] == 1u);
        alignas(uintptr_t) uint8_t unrelated_vm[0x98]{};
        unrelated_vm[0x10] = 1u;
        queued_flow.tick(reinterpret_cast<uintptr_t>(unrelated_vm));
        vise::core::NativeCallContext status{};
        CHECK(queued_registry.invoke(vise::story::flow_status_hash, status) == VISE_OK);
        CHECK(status.returns[0] == 0x10BB0C98u && status.returns[1] ==
              static_cast<uint64_t>(vise::story::FlowStatus::queued));

        // Verify Story Flow preflight passes player index 0 (not PLAYER::PLAYER_ID's
        // 64-bit pointer) to PLAYER::_GET_PLAYER_CHARACTER_HASH, and logs clear reasons
        // whenever preflight blocks.
        struct FakeProg {
            alignas(16) uint8_t bytes[0x160]{};
        };
        struct ImportEntry {
            uintptr_t program;
            uint32_t hash;
            uint32_t pad;
            uint64_t extra;
        };
        FakeProg root_prog{}, story_prog{}, shared_prog{}, modes_prog{};
        auto write_u32 = [](uint8_t* p, std::size_t off, uint32_t v) { std::memcpy(p + off, &v, sizeof(v)); };
        auto write_ptr = [](uint8_t* p, std::size_t off, uintptr_t v) { std::memcpy(p + off, &v, sizeof(v)); };
        write_u32(story_prog.bytes, 0x10u, 0x17CA1D94u);
        write_u32(shared_prog.bytes, 0x10u, 0x08D17348u);
        write_u32(modes_prog.bytes, 0x10u, 0x0E8E47D1u);
        ImportEntry imports[3]{
            {reinterpret_cast<uintptr_t>(story_prog.bytes), 0x17CA1D94u, 0u, 0u},
            {reinterpret_cast<uintptr_t>(shared_prog.bytes), 0x08D17348u, 0u, 0u},
            {reinterpret_cast<uintptr_t>(modes_prog.bytes), 0x0E8E47D1u, 0u, 0u},
        };
        write_u32(root_prog.bytes, 0x144u, 3u);
        write_ptr(root_prog.bytes, 0x148u, reinterpret_cast<uintptr_t>(imports));

        alignas(16) uint8_t story_vm[0x98]{};
        story_vm[0x10] = 1u;
        write_ptr(story_vm, 0x20u, reinterpret_cast<uintptr_t>(root_prog.bytes));

        // Place a large unused thread_local buffer so the test binary's static PE TLS
        // block (gs:[0x58][0]) safely covers offset +0x1478 without touching CRT TLS.
        static thread_local alignas(16) uint8_t g_story_tls_pad[0x4000]{};
        volatile uint8_t touch_tls = g_story_tls_pad[0];
        (void)touch_tls;
        const auto tls_slots = reinterpret_cast<const uintptr_t*>(__readgsqword(0x58));
        const uintptr_t slot0 = tls_slots ? tls_slots[0] : 0u;
        const uintptr_t pad_lo = reinterpret_cast<uintptr_t>(g_story_tls_pad);
        const uintptr_t pad_hi = pad_lo + sizeof(g_story_tls_pad);
        const bool tls_slot_safe = slot0 != 0u && (slot0 + 0x1470u >= pad_lo) && (slot0 + 0x1480u <= pad_hi);
        CHECK(tls_slot_safe);
        if (tls_slot_safe) {
            uint8_t saved_tls_bytes[16]{};
            std::memcpy(saved_tls_bytes, reinterpret_cast<const void*>(slot0 + 0x1470u), sizeof(saved_tls_bytes));
            write_ptr(reinterpret_cast<uint8_t*>(slot0), 0x1478u, reinterpret_cast<uintptr_t>(story_vm));
            const uint8_t tls_idx_bytes[4]{0u, 0u, 0u, 0u};
            CHECK(seed(tls_index_rva, tls_idx_bytes));

            static std::vector<std::string> flow_logs;
            auto capture_log = [](bool warn, const char* msg) {
                flow_logs.push_back(std::string(warn ? "W:" : "I:") + (msg ? msg : ""));
            };

            struct PreflightMock {
                uint32_t char_hash = 0x072B3FF4u;
                uint64_t saving = 0u;
                int32_t seen_player_idx = -1;
                int char_calls = 0;
                int player_id_calls = 0;
            } mock{};

            auto register_mocks = [&](vise::core::NativeRegistry& reg) {
                // Register a bogus pointer-like PLAYER::PLAYER_ID to prove StoryFlow does NOT use it.
                CHECK(reg.register_native(
                    0xBE0F39BFDF49C015ULL,
                    [](void* u, vise::core::NativeCallContext& ctx) noexcept -> vise_status_t {
                        auto& m = *static_cast<PreflightMock*>(u);
                        ++m.player_id_calls;
                        ctx.set_return_u64(0x00007FF812345678ULL);
                        return VISE_OK;
                    },
                    &mock, "PLAYER::PLAYER_ID") == VISE_OK);
                CHECK(reg.register_native(
                    0x6BB683FC651CCE47ULL,
                    [](void* u, vise::core::NativeCallContext& ctx) noexcept -> vise_status_t {
                        auto& m = *static_cast<PreflightMock*>(u);
                        ++m.char_calls;
                        m.seen_player_idx = ctx.arg_count > 0 ? static_cast<int32_t>(ctx.args[0]) : -99;
                        ctx.set_return_u64(m.seen_player_idx == 0 ? m.char_hash : 0u);
                        return VISE_OK;
                    },
                    &mock, "PLAYER::_GET_PLAYER_CHARACTER_HASH") == VISE_OK);
                CHECK(reg.register_native(
                    0xF5B05E48C919637EULL,
                    [](void* u, vise::core::NativeCallContext& ctx) noexcept -> vise_status_t {
                        auto& m = *static_cast<PreflightMock*>(u);
                        ctx.set_return_u64(m.saving);
                        return VISE_OK;
                    },
                    &mock, "MISC::_IS_SAVE_IN_PROGRESS") == VISE_OK);
            };

            // Case 1: Jason (slot 0) passes preflight and moves on to the collections check (stays queued).
            flow_logs.clear();
            mock = PreflightMock{0x072B3FF4u, 0u, -1, 0, 0};
            {
                vise::core::NativeRegistry reg;
                register_mocks(reg);
                vise::core::StoryFlow sf;
                sf.install(reinterpret_cast<uintptr_t>(image), reg, true, capture_log);
                vise::core::NativeCallContext r{};
                r.push_i32(0x10BB0C98);
                CHECK(reg.invoke(vise::story::flow_run_hash, r) == VISE_OK && r.returns[0] == 1u);
                sf.tick(reinterpret_cast<uintptr_t>(story_vm));
                CHECK(mock.player_id_calls == 0);
                CHECK(mock.char_calls == 1 && mock.seen_player_idx == 0);
                vise::core::NativeCallContext st{};
                CHECK(reg.invoke(vise::story::flow_status_hash, st) == VISE_OK);
                CHECK(st.returns[1] == static_cast<uint64_t>(vise::story::FlowStatus::queued));
            }

            // Case 2: Non-protagonist hash blocks and logs the exact character hash reason.
            flow_logs.clear();
            mock = PreflightMock{0x12345678u, 0u, -1, 0, 0};
            {
                vise::core::NativeRegistry reg;
                register_mocks(reg);
                vise::core::StoryFlow sf;
                sf.install(reinterpret_cast<uintptr_t>(image), reg, true, capture_log);
                vise::core::NativeCallContext r{};
                r.push_i32(0x10BB0C98);
                CHECK(reg.invoke(vise::story::flow_run_hash, r) == VISE_OK && r.returns[0] == 1u);
                sf.tick(reinterpret_cast<uintptr_t>(story_vm));
                vise::core::NativeCallContext st{};
                CHECK(reg.invoke(vise::story::flow_status_hash, st) == VISE_OK);
                CHECK(st.returns[1] == static_cast<uint64_t>(vise::story::FlowStatus::blocked));
                bool saw_hash_log = false;
                for (const auto& l : flow_logs) {
                    if (l.find("Story Flow blocked (preflight):") != std::string::npos &&
                        l.find("0x12345678") != std::string::npos)
                        saw_hash_log = true;
                }
                CHECK(saw_hash_log);
            }

            // Case 3: Save in progress blocks and logs the save reason.
            flow_logs.clear();
            mock = PreflightMock{0xD058819Fu, 1u, -1, 0, 0};
            {
                vise::core::NativeRegistry reg;
                register_mocks(reg);
                vise::core::StoryFlow sf;
                sf.install(reinterpret_cast<uintptr_t>(image), reg, true, capture_log);
                vise::core::NativeCallContext r{};
                r.push_i32(0x10BB0C98);
                CHECK(reg.invoke(vise::story::flow_run_hash, r) == VISE_OK && r.returns[0] == 1u);
                sf.tick(reinterpret_cast<uintptr_t>(story_vm));
                vise::core::NativeCallContext st{};
                CHECK(reg.invoke(vise::story::flow_status_hash, st) == VISE_OK);
                CHECK(st.returns[1] == static_cast<uint64_t>(vise::story::FlowStatus::blocked));
                bool saw_save_log = false;
                for (const auto& l : flow_logs) {
                    if (l.find("Story Flow blocked (preflight): save is in progress") != std::string::npos)
                        saw_save_log = true;
                }
                CHECK(saw_save_log);
            }

            std::memcpy(reinterpret_cast<void*>(slot0 + 0x1470u), saved_tls_bytes, sizeof(saved_tls_bytes));
        }
    }
    CHECK(VirtualFree(image, 0, MEM_RELEASE));
#endif
}

void test_mission_catalog_and_stage_parsing() {
    using namespace vise_menu::missions;

    CHECK(kMissionCatalog.size() == 105u);

    std::size_t with_stage1 = 0u;
    std::size_t without_stage1 = 0u;
    std::unordered_set<uint32_t> seen_hashes;
    for (const auto& m : kMissionCatalog) {
        CHECK(m.script_name != nullptr && m.script_name[0] != '\0');
        CHECK(m.mission_name != nullptr && m.mission_name[0] != '\0');
        const uint32_t h = m.script_hash();
        CHECK(h != 0u);
        CHECK(seen_hashes.insert(h).second);
        if (m.has_stage1) {
            CHECK(m.stage1_hash != 0u);
            ++with_stage1;
        } else {
            CHECK(m.stage1_hash == 0u);
            ++without_stage1;
        }
    }
    CHECK(with_stage1 == 99u);
    CHECK(without_stage1 == 6u);
    CHECK(count_missions_by_tier(MissionTestTier::VerifiedWorking) == 17u);
    CHECK(count_missions_by_tier(MissionTestTier::KnownCrash) == 4u);
    CHECK(count_missions_by_tier(MissionTestTier::NoThread) == 7u);
    CHECK(count_missions_by_tier(MissionTestTier::NeedsLauncher) == 1u);

    // Spot-check verified 1.0.2.1 stage 1 hashes from stage-tables-1.0.2.1.md.
    const auto* slam = find_mission_by_script_hash(vise_menu::natives::joaat32("slam_dunk"));
    CHECK(slam != nullptr && slam->stage1_hash == 0xDF503D08u && slam->tier == MissionTestTier::VerifiedWorking);
    const auto* credit = find_mission_by_script_hash(vise_menu::natives::joaat32("credit_check"));
    CHECK(credit != nullptr && credit->stage1_hash == 0x527EB29Cu && credit->tier == MissionTestTier::VerifiedWorking);
    const auto* company = find_mission_by_script_hash(vise_menu::natives::joaat32("mny_car_live"));
    CHECK(company != nullptr && company->stage1_hash == 0x288DA332u && company->has_warp_coords);
    const auto* pipework = find_mission_by_script_hash(vise_menu::natives::joaat32("keysbossneighborrent"));
    CHECK(pipework != nullptr && pipework->tier == MissionTestTier::KnownCrash);

    // Stage hash parser (0xHEX, trimmed, plaintext JOAAT32, invalid/overflow).
    uint32_t parsed = 0u;
    CHECK(parse_stage_hash_input("0xDF503D08", parsed) && parsed == 0xDF503D08u);
    CHECK(parse_stage_hash_input("  0x527eb29c  ", parsed) && parsed == 0x527EB29Cu);
    CHECK(parse_stage_hash_input("stage_one", parsed) && parsed == vise_menu::natives::joaat32("stage_one"));
    CHECK(!parse_stage_hash_input("", parsed) && parsed == 0u);
    CHECK(!parse_stage_hash_input("   ", parsed) && parsed == 0u);
    CHECK(!parse_stage_hash_input("0x100000000", parsed) && parsed == 0u);
    CHECK(!parse_stage_hash_input("0xZZZZ", parsed) && parsed == 0u);
    CHECK(!parse_stage_hash_input("0x0", parsed) && parsed == 0u);

    // Stage selection resolution.
    CHECK(resolve_selected_stage_hash(*slam, StageSelectionMode::Stage1, 0x11223344u) == 0xDF503D08u);
    CHECK(resolve_selected_stage_hash(*slam, StageSelectionMode::Stage0, 0x11223344u) == 0u);
    CHECK(resolve_selected_stage_hash(*slam, StageSelectionMode::CustomHash, 0x11223344u) == 0x11223344u);
    const auto* donnie = find_mission_by_script_hash(vise_menu::natives::joaat32("pilotrecoverstash"));
    CHECK(donnie != nullptr && !donnie->has_stage1);
    CHECK(resolve_selected_stage_hash(*donnie, StageSelectionMode::Stage1, 0u) == 0u);
}

void test_story_flow_catalog() {
    using namespace vise::story;
    std::unordered_set<uint32_t> seen;
    std::size_t titles = 0;
    uint8_t chapter = 1;
    for (const auto& mission : vise::story::missions) {
        CHECK(mission.node != 0u && seen.insert(mission.node).second);
        CHECK(find(mission.node) == &mission);
        CHECK(mission.chapter >= chapter && mission.chapter <= 5u);
        chapter = mission.chapter;
        if (mission.title[0] != '\0')
            ++titles;
    }
    CHECK(seen.size() == 266u && titles == 220u && chapter == 5u);

    bool ambiguous = false;
    const auto* gone_fishing = find("Gone Fishing", ambiguous);
    CHECK(gone_fishing && gone_fishing->node == 0x8584206Eu && !ambiguous);
    CHECK(find("INT_CHASE", ambiguous) == gone_fishing && !ambiguous);
    CHECK(find("0x8584206e", ambiguous) == gone_fishing && !ambiguous);
    CHECK(find("Prologue", ambiguous) == nullptr && ambiguous);
    CHECK(find("0x100000000", ambiguous) == nullptr && !ambiguous);
}

void test_mission_launch_guards_and_streamer() {
    using namespace vise_menu::missions;

    // 1. Active mission flag blocks launch.
    {
        MissionGuardInput in{};
        in.mission_flag_active = true;
        const auto res = evaluate_mission_launch_guard(in);
        CHECK(!res.allowed() && res.reason == MissionLaunchBlockReason::MissionFlagActive);
    }
    // 2. Active mission thread blocks launch.
    {
        MissionGuardInput in{};
        in.active_mission_thread_present = true;
        const auto res = evaluate_mission_launch_guard(in);
        CHECK(!res.allowed() && res.reason == MissionLaunchBlockReason::MissionThreadRunning);
    }
    // 3. 30-second streaming teardown cooldown blocks launch.
    {
        MissionGuardInput in{};
        in.teardown_cooldown_remaining_sec = 12.4;
        const auto res = evaluate_mission_launch_guard(in);
        CHECK(!res.allowed() && res.reason == MissionLaunchBlockReason::TeardownCooldownActive);
        CHECK(res.message.find("13s") != std::string::npos);
    }
    // 4. Known-crash missions blocked by default, allowed when explicitly unlocked.
    {
        MissionGuardInput in{};
        in.tier = MissionTestTier::KnownCrash;
        in.allow_risky_missions = false;
        CHECK(evaluate_mission_launch_guard(in).reason == MissionLaunchBlockReason::KnownCrashBlocked);
        in.allow_risky_missions = true;
        CHECK(evaluate_mission_launch_guard(in).allowed());
    }
    // 5. Missing script blocks launch.
    {
        MissionGuardInput in{};
        in.script_exists_in_store = false;
        CHECK(evaluate_mission_launch_guard(in).reason == MissionLaunchBlockReason::ScriptNotInStore);
    }
    // 6. 1-arg entry without managed GC descriptor blocks launch to prevent VM crash.
    {
        MissionGuardInput in{};
        in.entry_arg_count = 1u;
        in.has_managed_launch_descriptor = false;
        CHECK(evaluate_mission_launch_guard(in).reason == MissionLaunchBlockReason::RequiresManagedLaunchDescriptor);
        in.has_managed_launch_descriptor = true;
        CHECK(evaluate_mission_launch_guard(in).allowed());
    }

    // Single-script async streaming state machine.
    MissionStreamState st{};
    uint32_t requested = 0u;
    uint32_t released = 0u;
    bool loaded_flag = false;

    // Missing script returns NotFound without requesting.
    CHECK(begin_mission_script_stream(
        st, 0u, StageSelectionMode::Stage1, 0x1111u, true,
        [](uint32_t) { return false; },
        [](uint32_t) { return false; },
        [&](uint32_t h) { requested = h; },
        [&](uint32_t h) { released = h; }) == MissionStreamOutcome::NotFound);
    CHECK(requested == 0u && st.phase == MissionStreamPhase::NotFound);

    // Valid script streams and becomes Ready once loaded.
    CHECK(begin_mission_script_stream(
        st, 0u, StageSelectionMode::Stage1, 0x1111u, true,
        [](uint32_t) { return true; },
        [&](uint32_t) { return loaded_flag; },
        [&](uint32_t h) { requested = h; },
        [&](uint32_t h) { released = h; }) == MissionStreamOutcome::NoChange);
    CHECK(requested == kMissionCatalog[0].script_hash() && st.phase == MissionStreamPhase::StreamingScript);
    CHECK(advance_mission_stream_tick(
        st, 1.0, [&](uint32_t) { return loaded_flag; }, [&](uint32_t h) { released = h; }) == MissionStreamOutcome::NoChange);
    loaded_flag = true;
    CHECK(advance_mission_stream_tick(
        st, 0.5, [&](uint32_t) { return loaded_flag; }, [&](uint32_t h) { released = h; }) == MissionStreamOutcome::Ready);
    CHECK(st.phase == MissionStreamPhase::Ready);

    // Starting a second script releases the first script (single-script guarantee).
    const uint32_t first_hash = kMissionCatalog[0].script_hash();
    loaded_flag = false;
    CHECK(begin_mission_script_stream(
        st, 1u, StageSelectionMode::Stage1, 0x2222u, false,
        [](uint32_t) { return true; },
        [&](uint32_t) { return loaded_flag; },
        [&](uint32_t h) { requested = h; },
        [&](uint32_t h) { released = h; }) == MissionStreamOutcome::NoChange);
    CHECK(released == first_hash);
    CHECK(requested == kMissionCatalog[1].script_hash());

    // Timeout releases the pending script cleanly.
    released = 0u;
    CHECK(advance_mission_stream_tick(
        st, kMissionStreamTimeoutSec + 0.5,
        [](uint32_t) { return false; },
        [&](uint32_t h) { released = h; }) == MissionStreamOutcome::TimedOut);
    CHECK(released == kMissionCatalog[1].script_hash());
    CHECK(!st.script_requested && st.phase == MissionStreamPhase::TimedOut);
}

void test_anim_player_state_machine_and_catalog() {
    using namespace vise_menu::anims;

    // Curated catalog integrity + cross-verification against scenario_catalog.hpp.
    std::unordered_set<uint32_t> scenario_hashes;
    for (const auto& s : vise_menu::kScenarioCatalog) {
        scenario_hashes.insert(s.hash);
    }
    std::unordered_set<std::string> seen_ids;
    CHECK(kCuratedAnimPresets.size() == 48u);
    CHECK(kCuratedAnimCategories.size() == 7u);
    for (const auto& p : kCuratedAnimPresets) {
        CHECK(p.id != nullptr && p.id[0] != '\0');
        CHECK(seen_ids.insert(p.id).second);
        CHECK(p.scenario_hash != 0u);
        CHECK(scenario_hashes.count(p.scenario_hash) == 1u);
    }

    // Flags & ScriptedAnimParams builder.
    AnimPlaybackOptions opts{};
    opts.loop = true;
    opts.hold_last_frame = false;
    opts.upper_body = true;
    opts.movable = true;
    opts.playback_rate = 5.0f; // clamps to 2.50f
    CHECK(compute_anim_flags(opts) == (kAnimFlagLoop | kAnimFlagUpperBody | kAnimFlagSecondary));
    CHECK(sanitize_playback_rate(std::numeric_limits<float>::quiet_NaN()) == 1.0f);
    CHECK(sanitize_playback_rate(0.01f) == kMinPlaybackRate);
    CHECK(sanitize_playback_rate(9.0f) == kMaxPlaybackRate);

    const auto params = build_scripted_anim_params(
        0xAABBCCDDu, 0x11223344u, opts, {1.0f, 2.0f, 3.0f}, {0.1f, 0.2f, 0.3f});
    CHECK(params.blend_out_delta > 0.0f);
    CHECK(params.anim_dict_hash == 0xAABBCCDDu);
    CHECK(params.anim_clip_hash == 0x11223344u);
    CHECK(params.playback_rate == kMaxPlaybackRate);
    CHECK(params.anim_flags == (kAnimFlagLoop | kAnimFlagUpperBody | kAnimFlagSecondary));
    CHECK(params.secondary_flags == 1ULL);
    CHECK(params.initial_pos[0] == 1.0f && params.initial_pos[2] == 3.0f);

    // Hash/name parser & search filter & favorites.
    uint32_t h = 0u;
    CHECK(parse_hash_or_name_u32("0xDEADBEEF", h) && h == 0xDEADBEEFu);
    CHECK(parse_hash_or_name_u32("amb@world_human_smoking", h) &&
          h == vise_menu::natives::joaat32("amb@world_human_smoking"));
    CHECK(!parse_hash_or_name_u32("", h));
    CHECK(!parse_hash_or_name_u32("0x100000000", h));

    CHECK(matches_anim_filter(kCuratedAnimPresets[0], "HIP-HOP"));
    CHECK(matches_anim_filter(kCuratedAnimPresets[0], "dance"));
    CHECK(!matches_anim_filter(kCuratedAnimPresets[0], "pushups"));

    AnimFavorites favs;
    CHECK(favs.count() == 0u);
    CHECK(favs.toggle("dance_hiphop_high"));
    CHECK(favs.contains("dance_hiphop_high") && favs.count() == 1u);
    CHECK(!favs.toggle("dance_hiphop_high"));
    CHECK(!favs.contains("dance_hiphop_high") && favs.count() == 0u);

    AnimRequestState req{};
    uint32_t req_dict = 0u;
    uint32_t rem_dict = 0u;
    unsigned launches = 0;
    bool dict_loaded = false;
    bool playing = false;
    const auto request = [&](uint32_t dh) { req_dict = dh; };
    const auto remove = [&](uint32_t dh) { rem_dict = dh; };
    const auto exists = [](uint32_t) { return true; };
    const auto tick = [&](double dt) {
        return advance_anim_request_tick(req, dt, [&](uint32_t) { return dict_loaded; },
            [&](uint32_t dh, uint32_t ch, const AnimPlaybackOptions&) {
                CHECK(dh == req.dict_hash && ch == req.clip_hash);
                ++launches;
                return true;
            },
            [&](uint32_t, uint32_t) { return playing; }, remove);
    };

    CHECK(begin_anim_dict_request(req, 0x11111111u, 0x22222222u, "bad_dict", "clip", opts,
        [](uint32_t) { return false; }, request, remove) == AnimTickOutcome::DictMissing);
    CHECK(req_dict == 0u && req.phase == AnimRequestPhase::Idle);

    constexpr auto dict = "gameplay@locomotion@male_character@jason@special@dance@edm@relationship@with_lucia@style_a@loop";
    constexpr auto clip = "jason_0_loop_lf";
    uint32_t dance_dict = 0;
    uint32_t dance_clip = 0;
    CHECK(parse_hash_or_name_u32(dict, dance_dict) && dance_dict == 0x107952FEu);
    CHECK(parse_hash_or_name_u32(clip, dance_clip) && dance_clip == 0x99B3CDAEu);
    CHECK(begin_anim_dict_request(req, dance_dict, dance_clip, dict, clip, opts, exists, request, remove)
          == AnimTickOutcome::NoChange);
    CHECK(req_dict == dance_dict && req.phase == AnimRequestPhase::WaitingDict);
    CHECK(tick(1.0) == AnimTickOutcome::NoChange && launches == 0u);

    dict_loaded = true;
    CHECK(tick(0.25) == AnimTickOutcome::NoChange);
    CHECK(req.phase == AnimRequestPhase::WaitingPlayback && launches == 1u);
    CHECK(tick(0.25) == AnimTickOutcome::NoChange && launches == 1u);
    playing = true;
    CHECK(tick(0.25) == AnimTickOutcome::StartedPlaying && req.phase == AnimRequestPhase::Playing);

    CHECK(begin_anim_dict_request(req, dance_dict, 0x11111111u, dict, "bad_clip", opts,
          exists, request, remove) == AnimTickOutcome::NoChange);
    playing = false;
    CHECK(tick(0.25) == AnimTickOutcome::NoChange);
    CHECK(tick(kAnimStartTimeoutSec) == AnimTickOutcome::PlaybackFailed);
    CHECK(rem_dict == dance_dict && !req.dict_requested);

    dict_loaded = false;
    CHECK(begin_anim_dict_request(req, 0x55555555u, 0x66666666u, "slow_dict", "slow_clip", opts,
          exists, request, remove) == AnimTickOutcome::NoChange);
    CHECK(tick(kAnimDictLoadTimeoutSec) == AnimTickOutcome::TimedOut);
    CHECK(rem_dict == 0x55555555u && !req.dict_requested);

}

void test_protagonist_core_stats_clamping() {
    using namespace vise_menu::stats;

    const float nan_f = std::numeric_limits<float>::quiet_NaN();
    const float inf_f = std::numeric_limits<float>::infinity();

    CHECK(sanitize_max_health(-50) == kMinMaxHealth);
    CHECK(sanitize_max_health(500) == 500);
    CHECK(sanitize_max_health(99999) == kMaxMaxHealth);

    CHECK(sanitize_health_recharge_mult(nan_f) == 1.0f);
    CHECK(sanitize_health_recharge_mult(-2.0f) == kMinHealthRechargeMult);
    CHECK(sanitize_health_recharge_mult(25.0f) == kMaxHealthRechargeMult);

    CHECK(sanitize_health_recharge_pct(inf_f) == 1.0f);
    CHECK(sanitize_health_recharge_pct(-0.5f) == 0.0f);
    CHECK(sanitize_health_recharge_pct(2.5f) == 1.0f);

    CHECK(sanitize_stamina_depletion_mult(nan_f) == 1.0f);
    CHECK(sanitize_stamina_depletion_mult(-1.0f) == 0.0f);
    CHECK(sanitize_stamina_depletion_mult(8.0f) == kMaxStaminaDepletionMult);

    CHECK(sanitize_stamina_recharge_mult(nan_f) == 1.0f);
    CHECK(sanitize_stamina_recharge_mult(0.1f) == kMinStaminaRechargeMult);
    CHECK(sanitize_stamina_recharge_mult(42.0f) == kMaxStaminaRechargeMult);

    CHECK(sanitize_attribute_rank(-3) == 0);
    CHECK(sanitize_attribute_rank(7) == 7);
    CHECK(sanitize_attribute_rank(99) == 10);

    CHECK(sanitize_focus_meter(nan_f) == 0.0f);
    CHECK(sanitize_focus_meter(-10.0f) == 0.0f);
    CHECK(sanitize_focus_meter(150.0f) == 100.0f);

    CHECK(kCoreAttributes.size() == 4u);
    for (std::size_t i = 0u; i < kCoreAttributes.size(); ++i) {
        CHECK(kCoreAttributes[i].index == static_cast<int32_t>(i));
        CHECK(kCoreAttributes[i].name != nullptr && kCoreAttributes[i].name[0] != '\0');
    }

    // Offline safety: unbound Invoker never faults and produces clean defaults.
    vise_menu::natives::Invoker empty_inv{};
    const auto snap = sample_core_stats(empty_inv, vise::NativeHandle{});
    CHECK(!snap.valid);
    CHECK(format_core_summary(snap) == "Waiting for ped");

    CoreStatsSnapshot fake_snap{};
    fake_snap.valid = true;
    fake_snap.health = 250;
    fake_snap.max_health = 500;
    fake_snap.total_armour = 150.0f;
    CHECK(format_core_summary(fake_snap) == "HP 250/500 | ARM 150");

    CoreStatsState cs{};
    cs.max_health = 500;
    cs.health_boost_active = true;
    cs.modified_any = true;
    restore_core_stats_defaults(empty_inv, vise::NativeHandle{}, cs);
    CHECK(cs.max_health == kDefaultMaxHealth && !cs.health_boost_active && !cs.modified_any);
}

} // namespace

int main() {
    test_mission_catalog_and_stage_parsing();
    test_story_flow_catalog();
    test_story_flow_layout();
    test_mission_launch_guards_and_streamer();
    test_anim_player_state_machine_and_catalog();
    test_protagonist_core_stats_clamping();

    if (g_failures != 0) {
        std::fprintf(stderr, "missions_anims_stats_tests FAILED (%d failures)\n", g_failures);
        return 1;
    }
    std::printf("missions_anims_stats_tests PASSED (all assertions green)\n");
    return 0;
}
