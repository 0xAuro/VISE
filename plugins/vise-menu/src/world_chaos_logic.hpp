#pragma once

// Portable decisions for the World Chaos menu. No game calls: the trainer
// applies natives only when one of these plans says the feature is on, or a
// one-shot restore is still owed. Defaults are all off.

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace vise_menu::chaos_logic {

inline constexpr double kSweepIntervalSec = 0.75;
inline constexpr double kMaxTickStepSec = 0.25;
inline constexpr int kMaxDriversPerSweep = 8;
inline constexpr int kMaxWeaponPedsPerSweep = 6;
inline constexpr int kNearbyReadCap = 24;
inline constexpr int kMaxTracked = 32;

inline constexpr float kSpeedMin = 1.0f;
inline constexpr float kSpeedMax = 3.0f;
inline constexpr float kSpeedOffEpsilon = 0.001f;
inline constexpr float kCalmCruiseMps = 12.0f;
inline constexpr float kBaseCruiseMps = 15.0f;
inline constexpr float kRageCruiseMps = 32.0f;
inline constexpr float kMaxCruiseMps = 45.0f;
inline constexpr float kCalmAggressiveness = 0.5f;
inline constexpr float kCalmAbility = 0.5f;
inline constexpr float kRageRating = 1.0f;

// Default ambient wander mask from the 1.0.2.1 drive-style bits:
// 0 stop-for-cars, 1 stop-for-peds, 7 stop-at-lights, 14, 20 change-lanes.
inline constexpr uint32_t kDefaultDriveStyle = 0x00104083u;
// Same mask with the three stop bits cleared, plus bit 9 (into oncoming
// traffic) and bit 19 (short-cut links).
inline constexpr uint32_t kAggressiveDriveStyle = 0x00184200u;

inline constexpr int kCombatAbilityProfessional = 2;
inline constexpr int kCombatAbilityPoor = 0;
inline constexpr int kAttrAlwaysFight = 7;
inline constexpr uint32_t kStoryPopulation = 7u;

inline constexpr int kCopScaleMax = 3;
inline constexpr int kWantedFloorMax = 6;

enum TouchFlag : uint8_t {
    TouchDriver = 1u,
    TouchCombat = 2u,
    TouchGranted = 4u,
};

struct Config {
    bool rage_drivers = false;
    bool random_weapons = false;
    float traffic_speed_mult = 1.0f;
    int wanted_floor = 0;
    int cop_scale = 0;
};

struct TouchSlot {
    uint64_t lo = 0u;
    uint64_t hi = 0u;
    uint8_t flags = 0u;
};

struct WantedMemory {
    bool latched = false;
    int remembered = 0;
    int forced = 0;
};

enum class WantedOp { None, Set };

struct WantedDecision {
    WantedOp op = WantedOp::None;
    int level = 0;
};

struct DriverTune {
    float aggressiveness = kCalmAggressiveness;
    float ability = kCalmAbility;
    float cruise_mps = kCalmCruiseMps;
    uint32_t style = kDefaultDriveStyle;
    bool surge = false;
};

struct CopScalePlan {
    bool apply = false;
    float difficulty = 0.0f;
    bool chase = false;
    bool response_flag = false;
    bool force_max = false;
};

struct ChaosWeapon {
    uint32_t key;
    int ammo;
};

// Guns and melee from the verified 1.0.2.1 weapon catalog. Launchers,
// thrown explosives, and tools are left out.
inline constexpr std::array<ChaosWeapon, 24> kChaosWeapons = {{
    {0x63701876u, 120}, {0x29EB8AE0u, 120}, {0xB46F4EFEu, 150}, {0x362C337Eu, 120},
    {0x5875B5DCu, 120}, {0x9FCAD864u, 120}, {0xA0F6D6A7u, 120}, {0x7F0243FEu, 120},
    {0x78F78BADu, 250}, {0x5EA6E528u, 250}, {0x3B209582u, 250}, {0x42A2194Au, 250},
    {0x9B877501u, 250}, {0x73C0E6BDu, 80},  {0xF238661Cu, 80},  {0x2E40179Cu, 80},
    {0xE33BF980u, 80},  {0xD20C3144u, 240}, {0x298D4E30u, 240}, {0xA13BCF8Eu, 240},
    {0x4969611Cu, 1},   {0xED6E6008u, 1},   {0x29E48687u, 1},   {0x3DEF9F33u, 1},
}};

inline constexpr std::array<const char*, 9> kSpeedToasts = {{
    "Traffic speed 1.00x", "Traffic speed 1.25x", "Traffic speed 1.50x",
    "Traffic speed 1.75x", "Traffic speed 2.00x", "Traffic speed 2.25x",
    "Traffic speed 2.50x", "Traffic speed 2.75x", "Traffic speed 3.00x",
}};

inline constexpr std::array<const char*, 7> kWantedToasts = {{
    "Wanted floor off",   "Wanted floor 1 star",  "Wanted floor 2 stars",
    "Wanted floor 3 stars", "Wanted floor 4 stars", "Wanted floor 5 stars",
    "Wanted floor 6 stars",
}};

inline constexpr std::array<const char*, 4> kCopToasts = {{
    "Cop response off", "Cop response steady", "Cop response heavy", "Cop response maximum",
}};

inline constexpr std::array<float, 3> kCopDifficulty = {{0.35f, 0.70f, 1.0f}};

class SweepTimer {
public:
    [[nodiscard]] bool step(bool active, double dt) noexcept {
        if (!active) {
            accum_ = 0.0;
            return false;
        }
        if (!(dt > 0.0)) {
            return false;
        }
        accum_ += (dt < kMaxTickStepSec) ? dt : kMaxTickStepSec;
        if (accum_ < kSweepIntervalSec) {
            return false;
        }
        accum_ = 0.0;
        return true;
    }

    void reset() noexcept { accum_ = 0.0; }

private:
    double accum_ = 0.0;
};

struct Runtime {
    SweepTimer sweep{};
    SweepTimer cop_sweep{};
    bool sweep_armed = false;
    bool drive_armed = false;
    bool weapons_armed = false;
    bool cop_armed = false;
    int applied_cop_scale = 0;
    int last_incident = -1;
    bool chase_forced = false;
    bool response_forced = false;
    bool force_max_sent = false;
    WantedMemory wanted{};
    std::array<TouchSlot, kMaxTracked> touches{};

    [[nodiscard]] bool any_touch(uint8_t mask) const noexcept {
        for (const TouchSlot& slot : touches) {
            if ((slot.flags & mask) != 0u) {
                return true;
            }
        }
        return false;
    }

    [[nodiscard]] TouchSlot* find(uint64_t lo, uint64_t hi) noexcept {
        for (TouchSlot& slot : touches) {
            if (slot.flags != 0u && slot.lo == lo && slot.hi == hi) {
                return &slot;
            }
        }
        return nullptr;
    }

    [[nodiscard]] bool note(uint64_t lo, uint64_t hi, uint8_t flag) noexcept {
        if ((lo == 0u && hi == 0u) || flag == 0u) {
            return false;
        }
        if (TouchSlot* slot = find(lo, hi)) {
            slot->flags = static_cast<uint8_t>(slot->flags | flag);
            return true;
        }
        for (TouchSlot& slot : touches) {
            if (slot.flags == 0u) {
                slot.lo = lo;
                slot.hi = hi;
                slot.flags = flag;
                return true;
            }
        }
        return false;
    }

    void clear_mask(uint8_t mask) noexcept {
        for (TouchSlot& slot : touches) {
            slot.flags = static_cast<uint8_t>(slot.flags & static_cast<uint8_t>(~mask));
            if (slot.flags == 0u) {
                slot.lo = 0u;
                slot.hi = 0u;
            }
        }
    }

    [[nodiscard]] bool busy() const noexcept {
        return wanted.latched || cop_armed || drive_armed || weapons_armed || sweep_armed ||
               any_touch(0xFFu);
    }

    void reset() noexcept { *this = {}; }
};

[[nodiscard]] inline float sanitize_speed(float mult) noexcept {
    if (!std::isfinite(mult)) {
        return kSpeedMin;
    }
    return std::clamp(mult, kSpeedMin, kSpeedMax);
}

[[nodiscard]] inline bool speed_active(float mult) noexcept {
    return sanitize_speed(mult) > (kSpeedMin + kSpeedOffEpsilon);
}

[[nodiscard]] inline Config sanitize(Config cfg) noexcept {
    cfg.traffic_speed_mult = sanitize_speed(cfg.traffic_speed_mult);
    cfg.wanted_floor = std::clamp(cfg.wanted_floor, 0, kWantedFloorMax);
    cfg.cop_scale = std::clamp(cfg.cop_scale, 0, kCopScaleMax);
    return cfg;
}

[[nodiscard]] inline bool is_idle(const Config& cfg) noexcept {
    const Config clean = sanitize(cfg);
    return !clean.rage_drivers && !clean.random_weapons && !speed_active(clean.traffic_speed_mult) &&
           clean.wanted_floor <= 0 && clean.cop_scale <= 0;
}

[[nodiscard]] inline bool wants_drive_scan(const Config& cfg) noexcept {
    const Config clean = sanitize(cfg);
    return clean.rage_drivers || speed_active(clean.traffic_speed_mult);
}

[[nodiscard]] inline bool wants_weapon_scan(const Config& cfg) noexcept {
    return sanitize(cfg).random_weapons;
}

[[nodiscard]] inline int active_feature_count(const Config& cfg) noexcept {
    const Config clean = sanitize(cfg);
    int count = 0;
    if (clean.rage_drivers) {
        ++count;
    }
    if (clean.random_weapons) {
        ++count;
    }
    if (speed_active(clean.traffic_speed_mult)) {
        ++count;
    }
    if (clean.wanted_floor > 0) {
        ++count;
    }
    if (clean.cop_scale > 0) {
        ++count;
    }
    return count;
}

[[nodiscard]] inline const char* speed_toast(float mult) noexcept {
    const float snapped = sanitize_speed(mult);
    int idx = static_cast<int>(std::lround((static_cast<double>(snapped) - 1.0) / 0.25));
    idx = std::clamp(idx, 0, static_cast<int>(kSpeedToasts.size()) - 1);
    return kSpeedToasts[static_cast<std::size_t>(idx)];
}

[[nodiscard]] inline const char* wanted_toast(int floor) noexcept {
    const int clamped = std::clamp(floor, 0, kWantedFloorMax);
    return kWantedToasts[static_cast<std::size_t>(clamped)];
}

[[nodiscard]] inline const char* cop_toast(int scale) noexcept {
    const int clamped = std::clamp(scale, 0, kCopScaleMax);
    return kCopToasts[static_cast<std::size_t>(clamped)];
}

[[nodiscard]] inline WantedDecision decide_wanted(int floor, bool never_wanted, bool ped_alive,
                                                   int current, WantedMemory& mem) noexcept {
    floor = std::clamp(floor, 0, kWantedFloorMax);
    current = std::clamp(current, 0, kWantedFloorMax);
    WantedDecision decision{};
    if (never_wanted || !ped_alive) {
        if (mem.latched && (never_wanted || floor <= 0)) {
            mem = {};
        }
        return decision;
    }
    if (floor <= 0) {
        if (mem.latched && current == mem.forced) {
            decision.op = WantedOp::Set;
            decision.level = std::clamp(mem.remembered, 0, kWantedFloorMax);
        }
        mem = {};
        return decision;
    }
    if (current < floor) {
        if (!mem.latched) {
            mem.remembered = current;
            mem.latched = true;
        }
        mem.forced = floor;
        decision.op = WantedOp::Set;
        decision.level = floor;
    }
    return decision;
}

[[nodiscard]] inline DriverTune tune_driver(bool rage, bool damaged, float speed_mult) noexcept {
    const float mult = sanitize_speed(speed_mult);
    const bool fast = speed_active(mult);
    DriverTune tune{};
    tune.ability = rage ? kRageRating : kCalmAbility;
    if (rage) {
        tune.aggressiveness = kRageRating;
    } else if (fast) {
        tune.aggressiveness = std::clamp((mult - 1.0f) * 0.5f, 0.0f, 1.0f);
    }
    float cruise = kBaseCruiseMps * (fast ? mult : 1.0f);
    if (rage) {
        cruise = std::max(cruise, kRageCruiseMps);
    }
    tune.cruise_mps = std::clamp(cruise, kCalmCruiseMps, kMaxCruiseMps);
    tune.style = rage ? kAggressiveDriveStyle : kDefaultDriveStyle;
    tune.surge = rage && damaged;
    return tune;
}

[[nodiscard]] inline DriverTune calm_driver() noexcept {
    return {};
}

[[nodiscard]] inline CopScalePlan plan_cop_scale(int scale) noexcept {
    CopScalePlan plan{};
    const int clamped = std::clamp(scale, 0, kCopScaleMax);
    if (clamped <= 0) {
        return plan;
    }
    plan.apply = true;
    plan.difficulty = kCopDifficulty[static_cast<std::size_t>(clamped - 1)];
    plan.chase = clamped >= 2;
    plan.response_flag = clamped >= 3;
    plan.force_max = clamped >= 3;
    return plan;
}

[[nodiscard]] inline bool skip_ambient_driver(bool is_player, bool dead, uint32_t population,
                                              bool player_vehicle) noexcept {
    return is_player || dead || population == kStoryPopulation || player_vehicle;
}

[[nodiscard]] inline bool skip_ambient_ped(bool is_player, bool dead, uint32_t population,
                                           bool in_vehicle) noexcept {
    return is_player || dead || population == kStoryPopulation || in_vehicle;
}

[[nodiscard]] inline const ChaosWeapon& pick_weapon(uint64_t handle_lo) noexcept {
    const std::size_t index = static_cast<std::size_t>(handle_lo % kChaosWeapons.size());
    return kChaosWeapons[index];
}

[[nodiscard]] inline bool damaged_vehicle(int health, int max_health) noexcept {
    return max_health > 0 && health < max_health;
}

static_assert(kAggressiveDriveStyle == 0x00184200u);
static_assert((kDefaultDriveStyle & 0x83u) == 0x83u);
static_assert((kAggressiveDriveStyle & 0x83u) == 0u);
static_assert((kAggressiveDriveStyle & 0x200u) == 0x200u);
static_assert((kAggressiveDriveStyle & 0x80000u) == 0x80000u);
static_assert(kChaosWeapons.size() == 24u);

} // namespace vise_menu::chaos_logic
