#include "anim_player.hpp"
#include "mission_replay.hpp"
#include "protagonist_stats.hpp"
#include "scenario_catalog.hpp"

#include <vise_story.hpp>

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

    // Async anim dict request state machine.
    AnimRequestState req{};
    uint32_t req_dict = 0u;
    uint32_t rem_dict = 0u;
    uint32_t played_dict = 0u;
    uint32_t played_clip = 0u;

    // Missing dict fails fast without requesting.
    CHECK(begin_anim_dict_request(
        req, 0x11111111u, 0x22222222u, "bad_dict", "clip", opts,
        [](uint32_t) { return false; },
        [&](uint32_t dh) { req_dict = dh; },
        [&](uint32_t dh) { rem_dict = dh; }) == AnimTickOutcome::DictMissing);
    CHECK(req_dict == 0u && req.phase == AnimRequestPhase::DictMissing);

    // Existing dict transitions WaitingDict -> Playing when loaded.
    bool dict_loaded = false;
    CHECK(begin_anim_dict_request(
        req, 0x33333333u, 0x44444444u, "good_dict", "good_clip", opts,
        [](uint32_t) { return true; },
        [&](uint32_t dh) { req_dict = dh; },
        [&](uint32_t dh) { rem_dict = dh; }) == AnimTickOutcome::NoChange);
    CHECK(req_dict == 0x33333333u && req.phase == AnimRequestPhase::WaitingDict);

    CHECK(advance_anim_request_tick(
        req, 1.0,
        [&](uint32_t) { return dict_loaded; },
        [&](uint32_t dh, uint32_t ch, const AnimPlaybackOptions&) {
            played_dict = dh;
            played_clip = ch;
        },
        [&](uint32_t dh) { rem_dict = dh; }) == AnimTickOutcome::NoChange);

    dict_loaded = true;
    CHECK(advance_anim_request_tick(
        req, 0.25,
        [&](uint32_t) { return dict_loaded; },
        [&](uint32_t dh, uint32_t ch, const AnimPlaybackOptions&) {
            played_dict = dh;
            played_clip = ch;
        },
        [&](uint32_t dh) { rem_dict = dh; }) == AnimTickOutcome::StartedPlaying);
    CHECK(req.phase == AnimRequestPhase::Playing);
    CHECK(played_dict == 0x33333333u && played_clip == 0x44444444u);

    // Switching to another dict releases the previous dict, and timeout cleans up the new one.
    CHECK(begin_anim_dict_request(
        req, 0x55555555u, 0x66666666u, "slow_dict", "slow_clip", opts,
        [](uint32_t) { return true; },
        [&](uint32_t dh) { req_dict = dh; },
        [&](uint32_t dh) { rem_dict = dh; }) == AnimTickOutcome::NoChange);
    CHECK(rem_dict == 0x33333333u);

    rem_dict = 0u;
    CHECK(advance_anim_request_tick(
        req, kAnimDictLoadTimeoutSec + 0.1,
        [](uint32_t) { return false; },
        [](uint32_t, uint32_t, const AnimPlaybackOptions&) {},
        [&](uint32_t dh) { rem_dict = dh; }) == AnimTickOutcome::TimedOut);
    CHECK(rem_dict == 0x55555555u && !req.dict_requested && req.phase == AnimRequestPhase::TimedOut);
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
