#pragma once

// Binary-verified GTA VI 1.0.2.1 scripted-animation layout and vise.anim helpers.
// Dict and clip arguments are lowercased JOAAT32 hashes.

#include <vise.hpp>

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <string>
#include <string_view>
#include <vector>

namespace vise::luau::anim {

inline constexpr uint64_t kRequestAnimDict = 0xCDE06B4B579D5D52ULL;
inline constexpr uint64_t kHasAnimDictLoaded = 0xFF64BF35D8009017ULL;
inline constexpr uint64_t kRemoveAnimDict = 0xAC5CC2B9B89CEBAFULL;
inline constexpr uint64_t kDoesAnimDictExist = 0xF280EAF2AC80BB34ULL;
inline constexpr uint64_t kPlayEntityScriptedAnim = 0xB818030E885E113AULL;
inline constexpr uint64_t kStopAnimTask = 0x2BF15FF56800C95EULL;
inline constexpr uint64_t kStopAnimPlayback = 0x2DC73A2E11F7366DULL;
inline constexpr uint64_t kIsEntityPlayingAnim = 0x593B6EB7211B62A3ULL;
inline constexpr uint64_t kStopEntityAnim = 0x79216EA6879A6E26ULL;

inline constexpr uint64_t kFlagLoop = 1ULL << 0u;
inline constexpr uint64_t kFlagHoldLastFrame = 1ULL << 1u;
inline constexpr uint64_t kFlagUpperBody = 1ULL << 4u;
inline constexpr uint64_t kFlagSecondary = 1ULL << 5u;
inline constexpr uint64_t kFlagAdditive = 1ULL << 17u;
inline constexpr uint64_t kFlagUpperBodyOnly = 1ULL << 21u;
inline constexpr uint64_t kFlagBlockIk = 1ULL << 26u;

inline constexpr uint64_t kIkDisableLeg = 1ULL << 0u;
inline constexpr uint64_t kIkDisableArm = 1ULL << 1u;
inline constexpr uint64_t kIkDisableHead = 1ULL << 2u;
inline constexpr uint64_t kIkDisableTorso = 1ULL << 3u;
inline constexpr uint64_t kIkDisableAll = 0xFULL;

inline constexpr std::size_t kMaxPendingPlaysPerScript = 64u;
inline constexpr double kDefaultPlayTimeoutSec = 5.0;

// Size-tagged optional export from vise-vfs.asi: vise_vfs_get_anim_catalog_v1.
struct VfsAnimCatalogV1 {
    uint32_t size = 0;
    uint16_t abi_major = 0;
    uint16_t abi_minor = 0;
    uint64_t (VISE_CALL* generation)() = nullptr;
    std::size_t (VISE_CALL* copy_snapshot_json)(char* dst, std::size_t cap) = nullptr;
};

struct alignas(16) ScriptedAnimParams {
    uint64_t header = 0u;
    uint32_t anim_dict_hash = 0u;
    uint32_t anim_clip_hash = 0u;
    float blend_in_delta = 4.0f;
    float blend_out_delta = 4.0f;
    float playback_rate = 1.0f;
    int32_t duration_ms = -1;
    float start_phase = 0.0f;
    float weight = 1.0f;
    uint8_t pad_28[0x10]{};
    uint64_t anim_flags = 0u;
    uint64_t secondary_flags = 0u;
    uint64_t ik_control_flags = 0u;
    uint8_t pad_50[0x08]{};
    float initial_pos[3]{};
    uint32_t pad_64 = 0u;
    float initial_rot[3]{};
    uint8_t pad_74[0x08]{};
    uint32_t filter_hash_lo = 0u;
    uint32_t filter_hash_hi = 0u;
    uint32_t pad_84 = 0u;
    uint8_t b_flag = 0u;
    uint8_t pad_89[7]{};
};

static_assert(sizeof(ScriptedAnimParams) == 0x90u, "ScriptedAnimParams must be 0x90 bytes");
static_assert(alignof(ScriptedAnimParams) == 16u);
static_assert(offsetof(ScriptedAnimParams, header) == 0x00u);
static_assert(offsetof(ScriptedAnimParams, anim_dict_hash) == 0x08u);
static_assert(offsetof(ScriptedAnimParams, anim_clip_hash) == 0x0Cu);
static_assert(offsetof(ScriptedAnimParams, blend_in_delta) == 0x10u);
static_assert(offsetof(ScriptedAnimParams, blend_out_delta) == 0x14u);
static_assert(offsetof(ScriptedAnimParams, playback_rate) == 0x18u);
static_assert(offsetof(ScriptedAnimParams, duration_ms) == 0x1Cu);
static_assert(offsetof(ScriptedAnimParams, start_phase) == 0x20u);
static_assert(offsetof(ScriptedAnimParams, weight) == 0x24u);
static_assert(offsetof(ScriptedAnimParams, anim_flags) == 0x38u);
static_assert(offsetof(ScriptedAnimParams, secondary_flags) == 0x40u);
static_assert(offsetof(ScriptedAnimParams, ik_control_flags) == 0x48u);
static_assert(offsetof(ScriptedAnimParams, initial_pos) == 0x58u);
static_assert(offsetof(ScriptedAnimParams, initial_rot) == 0x68u);
static_assert(offsetof(ScriptedAnimParams, filter_hash_lo) == 0x7Cu);
static_assert(offsetof(ScriptedAnimParams, filter_hash_hi) == 0x80u);
static_assert(offsetof(ScriptedAnimParams, b_flag) == 0x88u);

struct AnimPlayOptions {
    float blend_in = 4.0f;
    float blend_out = 4.0f;
    float rate = 1.0f;
    int32_t duration_ms = -1;
    float start_phase = 0.0f;
    float weight = 1.0f;
    bool loop = false;
    bool hold_last_frame = false;
    bool upper_body = false;
    bool secondary = false;
    bool additive = false;
    bool block_ik = false;
    uint64_t extra_flags = 0u;
    uint64_t secondary_flags = 0u;
    uint64_t ik_flags = 0u;
    uint32_t filter_hash_lo = 0u;
    uint32_t filter_hash_hi = 0u;
    float pos[3]{};
    float rot[3]{};
};

#ifdef _MSC_VER
#pragma warning(push)
#pragma warning(disable : 4324)
#endif
struct PendingAnimPlay {
    ScriptedAnimParams params{};
    vise::NativeHandle entity{};
    uint32_t dict_hash = 0u;
    uint32_t clip_hash = 0u;
    double timeout_sec = kDefaultPlayTimeoutSec;
    double elapsed_sec = 0.0;
};
#ifdef _MSC_VER
#pragma warning(pop)
#endif

struct AnimScriptResources {
    std::vector<uint32_t> owned_dicts;
    std::vector<PendingAnimPlay> pending;
};

struct AnimClipInfo {
    std::string name;
    uint32_t hash32 = 0u;
    double duration = 0.0;
};

struct CustomAnimAsset {
    std::string kind;
    std::string name;
    std::string path;
    uint32_t hash32 = 0u;
    uint32_t str_index = 0u;
    bool addon = false;
    std::vector<AnimClipInfo> clips;
};

enum class HashParseKind { ok, empty, invalid };

struct HashParse {
    HashParseKind kind = HashParseKind::invalid;
    uint32_t value = 0u;
};

[[nodiscard]] inline uint32_t joaat32_lower(std::string_view text) noexcept
{
    uint32_t hash = 0u;
    for (unsigned char byte : text) {
        if (byte >= 'A' && byte <= 'Z')
            byte = static_cast<unsigned char>(byte - 'A' + 'a');
        hash += static_cast<uint32_t>(byte);
        hash += (hash << 10u);
        hash ^= (hash >> 6u);
    }
    hash += (hash << 3u);
    hash ^= (hash >> 11u);
    hash += (hash << 15u);
    return hash;
}

[[nodiscard]] inline HashParse parse_anim_hash_text(std::string_view raw) noexcept
{
    std::size_t begin = 0u;
    std::size_t end = raw.size();
    while (begin < end && (raw[begin] == ' ' || raw[begin] == '\t'))
        ++begin;
    while (end > begin && (raw[end - 1u] == ' ' || raw[end - 1u] == '\t'))
        --end;
    if (begin >= end)
        return {HashParseKind::empty, 0u};
    const std::string_view text = raw.substr(begin, end - begin);
    if (text.size() >= 2u && text[0] == '0' && (text[1] == 'x' || text[1] == 'X')) {
        if (text.size() < 3u || text.size() > 10u)
            return {HashParseKind::invalid, 0u};
        uint32_t value = 0u;
        for (std::size_t i = 2u; i < text.size(); ++i) {
            const unsigned char ch = static_cast<unsigned char>(text[i]);
            uint32_t nib = 0u;
            if (ch >= '0' && ch <= '9')
                nib = static_cast<uint32_t>(ch - '0');
            else if (ch >= 'a' && ch <= 'f')
                nib = static_cast<uint32_t>(10u + (ch - 'a'));
            else if (ch >= 'A' && ch <= 'F')
                nib = static_cast<uint32_t>(10u + (ch - 'A'));
            else
                return {HashParseKind::invalid, 0u};
            value = (value << 4u) | nib;
        }
        return {HashParseKind::ok, value};
    }
    for (unsigned char ch : text) {
        if (ch == 0u)
            return {HashParseKind::invalid, 0u};
    }
    return {HashParseKind::ok, joaat32_lower(text)};
}

[[nodiscard]] inline float sanitize_unit_float(float value, float fallback, float lo, float hi) noexcept
{
    if (!std::isfinite(value))
        return fallback;
    return std::clamp(value, lo, hi);
}

[[nodiscard]] inline ScriptedAnimParams build_scripted_anim_params(uint32_t dict_hash, uint32_t clip_hash,
                                                                   const AnimPlayOptions& opts) noexcept
{
    ScriptedAnimParams params{};
    params.anim_dict_hash = dict_hash;
    params.anim_clip_hash = clip_hash;
    params.blend_in_delta = sanitize_unit_float(opts.blend_in, 4.0f, 0.1f, 32.0f);
    params.blend_out_delta = sanitize_unit_float(opts.blend_out, 4.0f, 0.1f, 32.0f);
    params.playback_rate = sanitize_unit_float(opts.rate, 1.0f, 0.05f, 8.0f);
    params.duration_ms = opts.duration_ms;
    params.start_phase = sanitize_unit_float(opts.start_phase, 0.0f, 0.0f, 1.0f);
    params.weight = sanitize_unit_float(opts.weight, 1.0f, 0.0f, 1.0f);
    uint64_t flags = opts.extra_flags;
    if (opts.loop)
        flags |= kFlagLoop;
    if (opts.hold_last_frame)
        flags |= kFlagHoldLastFrame;
    if (opts.upper_body)
        flags |= kFlagUpperBody;
    if (opts.secondary)
        flags |= kFlagSecondary;
    if (opts.additive)
        flags |= kFlagAdditive;
    if (opts.block_ik)
        flags |= kFlagBlockIk;
    params.anim_flags = flags;
    params.secondary_flags = opts.secondary_flags;
    params.ik_control_flags = opts.ik_flags;
    params.filter_hash_lo = opts.filter_hash_lo;
    params.filter_hash_hi = opts.filter_hash_hi;
    params.initial_pos[0] = std::isfinite(opts.pos[0]) ? opts.pos[0] : 0.0f;
    params.initial_pos[1] = std::isfinite(opts.pos[1]) ? opts.pos[1] : 0.0f;
    params.initial_pos[2] = std::isfinite(opts.pos[2]) ? opts.pos[2] : 0.0f;
    params.initial_rot[0] = std::isfinite(opts.rot[0]) ? opts.rot[0] : 0.0f;
    params.initial_rot[1] = std::isfinite(opts.rot[1]) ? opts.rot[1] : 0.0f;
    params.initial_rot[2] = std::isfinite(opts.rot[2]) ? opts.rot[2] : 0.0f;
    return params;
}

[[nodiscard]] bool parse_custom_anim_json(std::string_view json, CustomAnimAsset& out) noexcept;
[[nodiscard]] bool parse_custom_anim_array_json(std::string_view json, std::vector<CustomAnimAsset>& out) noexcept;

// One vise.vfs.anim_registered object. Malformed payloads leave the catalog unchanged.
bool ingest_registered_payload(std::string_view json) noexcept;
void clear_custom_catalog() noexcept;
[[nodiscard]] std::vector<CustomAnimAsset> list_custom_assets();

void pump_pending_plays(vise::Host& host, AnimScriptResources& resources, double dt) noexcept;
void release_script_anims(vise::Host& host, AnimScriptResources& resources) noexcept;
void cancel_pending_for_entity(AnimScriptResources& resources, vise::NativeHandle entity) noexcept;
bool track_owned_dict(AnimScriptResources& resources, uint32_t dict_hash) noexcept;
bool untrack_owned_dict(AnimScriptResources& resources, uint32_t dict_hash) noexcept;

[[nodiscard]] bool natives_ready(const vise::Host& host) noexcept;
[[nodiscard]] bool native_request_dict(vise::Host& host, uint32_t dict_hash) noexcept;
[[nodiscard]] bool native_has_dict_loaded(vise::Host& host, uint32_t dict_hash, bool& loaded) noexcept;
[[nodiscard]] bool native_remove_dict(vise::Host& host, uint32_t dict_hash) noexcept;
[[nodiscard]] bool native_dict_exists(vise::Host& host, uint32_t dict_hash, bool& exists) noexcept;
[[nodiscard]] bool native_play(vise::Host& host, vise::NativeHandle entity, const ScriptedAnimParams& params) noexcept;
[[nodiscard]] bool native_stop_task(vise::Host& host, vise::NativeHandle entity, uint32_t dict_hash,
                                    uint32_t clip_hash, float blend_out) noexcept;
[[nodiscard]] bool native_stop_playback(vise::Host& host, vise::NativeHandle entity, bool secondary) noexcept;
[[nodiscard]] bool native_is_playing(vise::Host& host, vise::NativeHandle entity, uint32_t dict_hash,
                                     uint32_t clip_hash, int32_t task_flag, bool& playing) noexcept;

} // namespace vise::luau::anim
