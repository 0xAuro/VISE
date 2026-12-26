// Test fixture: stand-in `vise_core.dll` / `libvise_core.so` exporting the
// size-safe pull getters `vise_core_get_modshop_api_v1` and
// `vise_core_get_vehicle_durability_api_v1` for offline Luau ecosystem tests.

#include <vise/modshop_tables.hpp>
#include <vise/vehicle_durability.hpp>
#include <vise_story_script.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#ifdef _WIN32
#define FAKE_CORE_EXPORT __declspec(dllexport)
#else
#define FAKE_CORE_EXPORT __attribute__((visibility("default")))
#endif

namespace {

void copy_cstr(char* dst, std::size_t cap, std::string_view src) noexcept
{
    if (!dst || cap == 0u)
        return;
    const std::size_t n = std::min(src.size(), cap - 1u);
    if (n > 0u)
        std::memcpy(dst, src.data(), n);
    dst[n] = '\0';
}

struct MockPart {
    std::string id;
    std::string mod_id;
    uint64_t owner_tag = 0u;
    uint32_t item_hash = 0u;
    uint32_t part_hash = 0u;
    uint32_t slot_hash = 0u;
    uint32_t shop_hash = vise::core::kModShopCarShop;
    uint32_t list_hash = 0u;
    uint32_t price = 0u;
    bool has_price = false;
    float strength = 0.0f;
    bool has_strength = false;
    float dent_scale = 1.0f;
    float coverage = 1.0f;
    bool installed = false;
    std::string reason;
};

struct MockRule {
    uint64_t owner_tag = 0u;
    std::string id;
    float min_strength = 0.0f;
    float max_strength = 0.0f;
    float dent_scale = 1.0f;
};

struct MockVehicleOverride {
    uint64_t owner_tag = 0u;
    uint64_t guid_lo = 0u;
    uint64_t guid_hi = 0u;
    float scale = 1.0f;
};

struct FakeCoreState {
    std::mutex mutex;

    bool modshop_enabled = true;
    bool modshop_available = true;
    uint32_t modshop_api_size = static_cast<uint32_t>(sizeof(vise_modshop_api_v1));
    uint32_t modshop_version = VISE_MODSHOP_API_VERSION;
    std::string modshop_status = "ready";
    std::vector<MockPart> parts;
    std::vector<std::pair<uint32_t, uint32_t>> live_prices;
    uint32_t modshop_clear_owner_calls = 0u;

    bool durability_enabled = true;
    bool durability_available = true;
    uint32_t durability_api_size = static_cast<uint32_t>(sizeof(vise_vehicle_durability_api_v1));
    uint32_t durability_version = VISE_VEHICLE_DURABILITY_API_VERSION;
    int vehicle_dent_mode = 0; // 0 = OK, 1 = NOT_SUPPORTED, 2 = NOT_FOUND
    std::vector<MockRule> rules;
    std::set<uint64_t> glass_owners;
    std::set<uint64_t> windscreen_owners;
    std::vector<MockVehicleOverride> vehicle_overrides;
    uint32_t durability_clear_owner_calls = 0u;

    uint64_t crashes = 0u;
    uint64_t dents_applied = 0u;
    uint64_t dents_suppressed = 0u;
    uint64_t glass_hits = 0u;
    uint64_t glass_kept = 0u;
    uint64_t ejections = 0u;
    uint64_t ejections_blocked = 0u;

    bool story_enabled = true;
    uint32_t story_api_size = static_cast<uint32_t>(sizeof(vise_story_script_api_v1));
    uint32_t story_version = VISE_STORY_SCRIPT_API_VERSION;
    struct StoryProgram {
        std::vector<vise_story_entry_v1> entries;
        std::vector<vise_story_type_v1> types;
    };
    std::vector<std::pair<uint32_t, StoryProgram>> programs;
    vise_story_result launch_result = VISE_STORY_QUEUED;
    vise_story_result status_result = VISE_STORY_STARTED;
    uint32_t status_thread = 77u;
    uint32_t next_request = 0u;
    uint32_t last_request = 0u;
    uint32_t last_script = 0u;
    uint32_t last_payload = 0u;
    uint32_t last_stage = 0u;
};

FakeCoreState& state()
{
    static FakeCoreState s;
    return s;
}

void fill_part_status(const MockPart& p, bool available, vise_modshop_part_status_v1& out) noexcept
{
    const uint32_t caller_size = out.size;
    std::memset(&out, 0, sizeof(out));
    out.size = caller_size >= sizeof(out) ? static_cast<uint32_t>(sizeof(out)) : caller_size;
    out.item_hash = p.item_hash;
    out.part_hash = p.part_hash;
    out.slot_hash = p.slot_hash;
    out.shop_hash = p.shop_hash;
    out.list_hash = p.list_hash;
    out.price = p.price;
    out.has_price = p.has_price ? 1 : 0;
    out.strength = p.strength;
    out.has_strength = p.has_strength ? 1 : 0;
    out.dent_scale = p.dent_scale;
    out.coverage = p.coverage;
    out.installed = p.installed ? 1 : 0;
    out.available = available ? 1 : 0;
    out.is_runtime = p.owner_tag != 0u ? 1 : 0;
    out.owner_tag = p.owner_tag;
    copy_cstr(out.id, sizeof(out.id), p.id);
    copy_cstr(out.mod_id, sizeof(out.mod_id), p.mod_id);
    copy_cstr(out.reason, sizeof(out.reason), p.reason);
}

int32_t VISE_CALL ms_is_available(void* ctx)
{
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    return st->modshop_available ? 1 : 0;
}

vise_status_t VISE_CALL ms_status(void* ctx, char* out_buf, uint32_t buf_cap)
{
    if (!ctx || !out_buf || buf_cap == 0u)
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    copy_cstr(out_buf, buf_cap, st->modshop_status);
    return VISE_OK;
}

vise_status_t VISE_CALL ms_list_shop_items(void* ctx, uint32_t shop_hash,
                                           vise_modshop_part_status_v1* out, uint32_t cap,
                                           uint32_t* out_count)
{
    if (!ctx || !out_count)
        return VISE_ERR_INVALID_ARG;
    if (cap == 0u) {
        *out_count = 0u;
        return VISE_OK;
    }
    if (!out)
        return VISE_ERR_INVALID_ARG;
    for (uint32_t i = 0u; i < cap; ++i) {
        if (out[i].size < sizeof(vise_modshop_part_status_v1))
            return VISE_ERR_INVALID_ARG;
    }
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    uint32_t written = 0u;
    for (const auto& p : st->parts) {
        if (written >= cap)
            break;
        if (shop_hash != 0u && p.shop_hash != shop_hash)
            continue;
        fill_part_status(p, st->modshop_available, out[written++]);
    }
    *out_count = written;
    return VISE_OK;
}

vise_status_t VISE_CALL ms_list_registered(void* ctx, vise_modshop_part_status_v1* out,
                                           uint32_t cap, uint32_t* out_count)
{
    return ms_list_shop_items(ctx, 0u, out, cap, out_count);
}

vise_status_t VISE_CALL ms_get_part_status(void* ctx, const char* id,
                                           vise_modshop_part_status_v1* out)
{
    if (!ctx || !id || !out || out->size < sizeof(vise_modshop_part_status_v1))
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    const std::string_view key(id);
    for (const auto& p : st->parts) {
        if (p.id == key) {
            fill_part_status(p, st->modshop_available, *out);
            return VISE_OK;
        }
    }
    std::memset(out, 0, sizeof(*out));
    out->size = static_cast<uint32_t>(sizeof(*out));
    out->available = st->modshop_available ? 1 : 0;
    copy_cstr(out->id, sizeof(out->id), key);
    copy_cstr(out->reason, sizeof(out->reason), "missing");
    return VISE_ERR_NOT_FOUND;
}

vise_status_t VISE_CALL ms_apply_declarative(void*, const char*, uint32_t, char* out_error,
                                             uint32_t error_cap)
{
    copy_cstr(out_error, error_cap, "startup PSO hooks already installed");
    return VISE_ERR_UNAVAILABLE;
}

vise_status_t VISE_CALL ms_register_part(void* ctx, uint64_t owner_tag,
                                         const vise_modshop_part_register_v1* part)
{
    if (!ctx || owner_tag == 0u || !part || part->size < sizeof(vise_modshop_part_register_v1) ||
        !part->id || part->id[0] == '\0') {
        return VISE_ERR_INVALID_ARG;
    }
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    const std::string_view key(part->id);
    for (auto& p : st->parts) {
        if (p.id == key) {
            if (p.owner_tag != owner_tag)
                return VISE_ERR_ALREADY_REGISTERED;
            p.item_hash = part->item_hash;
            p.part_hash = part->part_hash;
            p.slot_hash = part->slot_hash;
            p.shop_hash = part->shop_hash != 0u ? part->shop_hash : vise::core::kModShopCarShop;
            p.list_hash = part->list_hash;
            p.price = part->price;
            p.has_price = part->has_price != 0;
            p.strength = part->strength;
            p.has_strength = part->has_strength != 0;
            p.coverage = part->coverage;
            p.dent_scale = part->dent_scale;
            return VISE_OK;
        }
    }
    MockPart mp{};
    mp.id = std::string(key);
    mp.mod_id = part->mod_id ? std::string(part->mod_id) : "runtime";
    mp.owner_tag = owner_tag;
    mp.item_hash = part->item_hash;
    mp.part_hash = part->part_hash;
    mp.slot_hash = part->slot_hash;
    mp.shop_hash = part->shop_hash != 0u ? part->shop_hash : vise::core::kModShopCarShop;
    mp.list_hash = part->list_hash;
    mp.price = part->price;
    mp.has_price = part->has_price != 0;
    mp.strength = part->strength;
    mp.has_strength = part->has_strength != 0;
    mp.coverage = part->coverage;
    mp.dent_scale = part->dent_scale;
    mp.installed = false;
    mp.reason = "runtime_only";
    st->parts.push_back(std::move(mp));
    return VISE_OK;
}

vise_status_t VISE_CALL ms_remove_part(void* ctx, uint64_t owner_tag, const char* id)
{
    if (!ctx || owner_tag == 0u || !id || id[0] == '\0')
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    const std::string_view key(id);
    for (auto it = st->parts.begin(); it != st->parts.end(); ++it) {
        if (it->owner_tag == owner_tag && it->id == key) {
            st->parts.erase(it);
            return VISE_OK;
        }
    }
    return VISE_ERR_NOT_FOUND;
}

uint32_t VISE_CALL ms_clear_owner(void* ctx, uint64_t owner_tag)
{
    if (!ctx || owner_tag == 0u)
        return 0u;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    ++st->modshop_clear_owner_calls;
    const std::size_t before = st->parts.size();
    st->parts.erase(std::remove_if(st->parts.begin(), st->parts.end(),
                                   [owner_tag](const MockPart& p) {
                                       return p.owner_tag == owner_tag;
                                   }),
                    st->parts.end());
    return static_cast<uint32_t>(before - st->parts.size());
}

vise_status_t VISE_CALL ms_stats(void* ctx, vise_modshop_stats_v1* out)
{
    if (!ctx || !out || out->size < sizeof(vise_modshop_stats_v1))
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    std::memset(out, 0, sizeof(*out));
    out->size = static_cast<uint32_t>(sizeof(*out));
    out->mods_queued = 1u;
    out->parts_registered = static_cast<uint32_t>(st->parts.size());
    out->files_edited = 2u;
    out->live_price_sites = static_cast<uint32_t>(st->live_prices.size());
    out->edited_mask = VISE_MODSHOP_EDIT_BIT_PRICES | VISE_MODSHOP_EDIT_BIT_PARTS;
    return VISE_OK;
}

int32_t VISE_CALL ms_set_price(void* ctx, uint32_t item_hash, uint32_t price)
{
    if (!ctx || item_hash == 0u)
        return 0;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    for (auto& kv : st->live_prices) {
        if (kv.first == item_hash) {
            kv.second = price;
            return 1;
        }
    }
    return 0;
}

int32_t VISE_CALL ms_get_price(void* ctx, uint32_t item_hash, uint32_t* out_price)
{
    if (!ctx || !out_price || item_hash == 0u)
        return 0;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    for (const auto& kv : st->live_prices) {
        if (kv.first == item_hash) {
            *out_price = kv.second;
            return 1;
        }
    }
    return 0;
}

int32_t VISE_CALL ms_has_part(void* ctx, uint32_t part_hash)
{
    if (!ctx || part_hash == 0u)
        return 0;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    for (const auto& p : st->parts) {
        if (p.part_hash == part_hash)
            return 1;
    }
    return 0;
}

int32_t VISE_CALL dur_is_available(void* ctx)
{
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    return st->durability_available ? 1 : 0;
}

vise_status_t VISE_CALL dur_add_crumple_rule(void* ctx, uint64_t owner_tag,
                                             const vise_crumple_rule_v1* rule)
{
    if (!ctx || !rule || rule->size < sizeof(vise_crumple_rule_v1) || rule->id[0] == '\0')
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    const std::string_view key(rule->id);
    for (auto& existing : st->rules) {
        if (existing.id == key) {
            if (existing.owner_tag != owner_tag)
                return VISE_ERR_ALREADY_REGISTERED;
            existing.min_strength = rule->min_strength;
            existing.max_strength = rule->max_strength;
            existing.dent_scale = rule->dent_scale;
            return VISE_OK;
        }
    }
    st->rules.push_back(
        MockRule{owner_tag, std::string(key), rule->min_strength, rule->max_strength, rule->dent_scale});
    return VISE_OK;
}

vise_status_t VISE_CALL dur_remove_crumple_rule(void* ctx, uint64_t owner_tag, const char* rule_id)
{
    if (!ctx || !rule_id || rule_id[0] == '\0')
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    const std::string_view key(rule_id);
    for (auto it = st->rules.begin(); it != st->rules.end(); ++it) {
        if (it->owner_tag == owner_tag && it->id == key) {
            st->rules.erase(it);
            return VISE_OK;
        }
    }
    return VISE_ERR_NOT_FOUND;
}

uint32_t VISE_CALL dur_clear_owner_rules(void* ctx, uint64_t owner_tag)
{
    if (!ctx || owner_tag == 0u)
        return 0u;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    ++st->durability_clear_owner_calls;
    const std::size_t before = st->rules.size();
    st->rules.erase(std::remove_if(st->rules.begin(), st->rules.end(),
                                   [owner_tag](const MockRule& r) {
                                       return r.owner_tag == owner_tag;
                                   }),
                    st->rules.end());
    return static_cast<uint32_t>(before - st->rules.size());
}

vise_status_t VISE_CALL dur_set_vehicle_dent_scale(void* ctx, uint64_t owner_tag, uint64_t guid_lo,
                                                   uint64_t guid_hi, float scale)
{
    if (!ctx || (guid_lo == 0u && guid_hi == 0u))
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    if (st->vehicle_dent_mode == 1)
        return VISE_ERR_NOT_SUPPORTED;
    if (st->vehicle_dent_mode == 2)
        return VISE_ERR_NOT_FOUND;

    auto it = std::find_if(st->vehicle_overrides.begin(), st->vehicle_overrides.end(),
                           [&](const MockVehicleOverride& o) {
                               return o.owner_tag == owner_tag && o.guid_lo == guid_lo &&
                                      o.guid_hi == guid_hi;
                           });
    if (scale <= 0.0f) {
        if (it != st->vehicle_overrides.end())
            st->vehicle_overrides.erase(it);
        return VISE_OK;
    }
    if (it != st->vehicle_overrides.end()) {
        it->scale = scale;
    } else {
        st->vehicle_overrides.push_back(MockVehicleOverride{owner_tag, guid_lo, guid_hi, scale});
    }
    return VISE_OK;
}

vise_status_t VISE_CALL dur_set_glass_crash_safe(void* ctx, uint64_t owner_tag, int32_t enabled)
{
    if (!ctx)
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    if (enabled != 0)
        st->glass_owners.insert(owner_tag);
    else
        st->glass_owners.erase(owner_tag);
    return VISE_OK;
}

vise_status_t VISE_CALL dur_set_windscreen_eject_safe(void* ctx, uint64_t owner_tag,
                                                      int32_t enabled)
{
    if (!ctx)
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    if (enabled != 0)
        st->windscreen_owners.insert(owner_tag);
    else
        st->windscreen_owners.erase(owner_tag);
    return VISE_OK;
}

vise_status_t VISE_CALL dur_stats(void* ctx, vise_durability_stats_v1* out)
{
    if (!ctx || !out || out->size < sizeof(vise_durability_stats_v1))
        return VISE_ERR_INVALID_ARG;
    auto* st = static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st->mutex);
    const uint32_t caller_size = out->size;
    std::memset(out, 0, sizeof(*out));
    out->size = caller_size;
    out->rules = static_cast<uint32_t>(st->rules.size());
    out->glass_safe_owners = static_cast<uint32_t>(st->glass_owners.size());
    out->windscreen_safe_owners = static_cast<uint32_t>(st->windscreen_owners.size());
    out->hooks_mask = st->durability_available
                          ? (VISE_DURABILITY_HOOK_CRUMPLE | VISE_DURABILITY_HOOK_MAY_BE_HIT |
                             VISE_DURABILITY_HOOK_TAKE_HIT | VISE_DURABILITY_HOOK_GLASS_HIT |
                             VISE_DURABILITY_HOOK_THROWN)
                          : 0u;
    out->crashes = st->crashes;
    out->dents_applied = st->dents_applied;
    out->dents_suppressed = st->dents_suppressed;
    out->glass_hits = st->glass_hits;
    out->glass_kept = st->glass_kept;
    out->ejections = st->ejections;
    out->ejections_blocked = st->ejections_blocked;
    return VISE_OK;
}

FakeCoreState::StoryProgram* find_program(FakeCoreState& st, uint32_t script) noexcept
{
    for (auto& entry : st.programs) {
        if (entry.first == script)
            return &entry.second;
    }
    return nullptr;
}

int VISE_CALL story_inspect(void* ctx, uint32_t script, vise_story_entry_v1* out, uint32_t capacity,
                            uint32_t* count)
{
    if (!ctx || !count || (capacity && !out))
        return 0;
    auto& st = *static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st.mutex);
    const auto* program = find_program(st, script);
    if (!program) {
        *count = 0u;
        return 0;
    }
    *count = static_cast<uint32_t>(program->entries.size());
    const uint32_t n = std::min<uint32_t>(capacity, *count);
    for (uint32_t i = 0; i < n; ++i)
        out[i] = program->entries[i];
    return 1;
}

int VISE_CALL story_inspect_type(void* ctx, uint32_t script, uint64_t hash, uint32_t index,
                                 vise_story_type_v1* out)
{
    if (!ctx || !out)
        return 0;
    auto& st = *static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st.mutex);
    const auto* program = find_program(st, script);
    if (!program)
        return 0;
    if (hash == 0u) {
        if (index >= program->types.size())
            return 0;
        *out = program->types[index];
        return 1;
    }
    for (const auto& type : program->types) {
        if (type.type_hash == hash) {
            *out = type;
            return 1;
        }
    }
    return 0;
}

uint32_t VISE_CALL story_list_types(void* ctx, uint32_t script, vise_story_type_v1* out,
                                    uint32_t capacity)
{
    if (!ctx || !out || !capacity)
        return 0;
    auto& st = *static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st.mutex);
    const auto* program = find_program(st, script);
    if (!program)
        return 0;
    const uint32_t n = std::min<uint32_t>(capacity, static_cast<uint32_t>(program->types.size()));
    for (uint32_t i = 0; i < n; ++i)
        out[i] = program->types[i];
    return n;
}

vise_story_result VISE_CALL story_launch(void* ctx, const vise_story_launch_v1* options,
                                         const void* bytes, uint32_t length, uint32_t* request_id)
{
    if (!ctx || !options || !request_id)
        return VISE_STORY_UNAVAILABLE;
    *request_id = 0u;
    auto& st = *static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st.mutex);
    if (length > UINT16_MAX || (length && !bytes))
        return VISE_STORY_SIZE_MISMATCH;
    if (!find_program(st, options->script_hash))
        return VISE_STORY_NOT_LOADED;
    if (!++st.next_request)
        ++st.next_request;
    st.last_request = st.next_request;
    st.last_script = options->script_hash;
    st.last_payload = length;
    st.last_stage = options->stage_hash;
    *request_id = st.last_request;
    return st.launch_result;
}

vise_story_result VISE_CALL story_status(void* ctx, uint32_t request_id, uint32_t* thread_id)
{
    if (!ctx || !thread_id)
        return VISE_STORY_UNAVAILABLE;
    auto& st = *static_cast<FakeCoreState*>(ctx);
    std::lock_guard<std::mutex> lock(st.mutex);
    if (request_id == 0u || request_id != st.last_request) {
        *thread_id = 0u;
        return VISE_STORY_IDLE;
    }
    *thread_id = st.status_result == VISE_STORY_STARTED || st.status_result == VISE_STORY_GC_CHANGED ||
                         st.status_result == VISE_STORY_SETUP_FAILED
                     ? st.status_thread
                     : 0u;
    return st.status_result;
}

} // namespace

extern "C" {

FAKE_CORE_EXPORT int VISE_CALL vise_core_get_modshop_api_v1(void* out_api, uint32_t api_size)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    if (!st.modshop_enabled || !out_api ||
        api_size < offsetof(vise_modshop_api_v1, ctx) + sizeof(void*)) {
        return 0;
    }
    vise_modshop_api_v1 live{};
    live.size = st.modshop_api_size;
    live.version = st.modshop_version;
    live.ctx = &st;
    live.is_available = &ms_is_available;
    live.status = &ms_status;
    live.list_registered = &ms_list_registered;
    live.list_shop_items = &ms_list_shop_items;
    live.get_part_status = &ms_get_part_status;
    live.apply_declarative = &ms_apply_declarative;
    live.register_part = &ms_register_part;
    live.remove_part = &ms_remove_part;
    live.clear_owner = &ms_clear_owner;
    live.stats = &ms_stats;
    live.set_price = &ms_set_price;
    live.get_price = &ms_get_price;
    live.has_part = &ms_has_part;

    const uint32_t max_copy = std::min<uint32_t>(api_size, static_cast<uint32_t>(sizeof(live)));
    const uint32_t copy_bytes = std::min<uint32_t>(max_copy, live.size);
    std::memcpy(out_api, &live, copy_bytes);
    std::memcpy(out_api, &copy_bytes, sizeof(copy_bytes));
    return 1;
}

FAKE_CORE_EXPORT int VISE_CALL vise_core_get_vehicle_durability_api_v1(void* out_api,
                                                                       uint32_t api_size)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    if (!st.durability_enabled || !out_api ||
        api_size < offsetof(vise_vehicle_durability_api_v1, ctx) + sizeof(void*)) {
        return 0;
    }
    vise_vehicle_durability_api_v1 live{};
    live.size = st.durability_api_size;
    live.version = st.durability_version;
    live.ctx = &st;
    live.is_available = &dur_is_available;
    live.add_crumple_rule = &dur_add_crumple_rule;
    live.remove_crumple_rule = &dur_remove_crumple_rule;
    live.clear_owner_rules = &dur_clear_owner_rules;
    live.set_vehicle_dent_scale = &dur_set_vehicle_dent_scale;
    live.set_glass_crash_safe = &dur_set_glass_crash_safe;
    live.set_windscreen_eject_safe = &dur_set_windscreen_eject_safe;
    live.stats = &dur_stats;

    const uint32_t max_copy = std::min<uint32_t>(api_size, static_cast<uint32_t>(sizeof(live)));
    const uint32_t copy_bytes = std::min<uint32_t>(max_copy, live.size);
    std::memcpy(out_api, &live, copy_bytes);
    std::memcpy(out_api, &copy_bytes, sizeof(copy_bytes));
    return 1;
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_reset(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.modshop_enabled = true;
    st.modshop_available = true;
    st.modshop_api_size = static_cast<uint32_t>(sizeof(vise_modshop_api_v1));
    st.modshop_version = VISE_MODSHOP_API_VERSION;
    st.modshop_status = "ready";
    st.parts.clear();
    st.live_prices.clear();
    st.modshop_clear_owner_calls = 0u;

    st.durability_enabled = true;
    st.durability_available = true;
    st.durability_api_size = static_cast<uint32_t>(sizeof(vise_vehicle_durability_api_v1));
    st.durability_version = VISE_VEHICLE_DURABILITY_API_VERSION;
    st.vehicle_dent_mode = 0;
    st.rules.clear();
    st.glass_owners.clear();
    st.windscreen_owners.clear();
    st.vehicle_overrides.clear();
    st.durability_clear_owner_calls = 0u;

    st.crashes = 0u;
    st.dents_applied = 0u;
    st.dents_suppressed = 0u;
    st.glass_hits = 0u;
    st.glass_kept = 0u;
    st.ejections = 0u;
    st.ejections_blocked = 0u;

    st.story_enabled = true;
    st.story_api_size = static_cast<uint32_t>(sizeof(vise_story_script_api_v1));
    st.story_version = VISE_STORY_SCRIPT_API_VERSION;
    st.programs.clear();
    st.launch_result = VISE_STORY_QUEUED;
    st.status_result = VISE_STORY_STARTED;
    st.status_thread = 77u;
    st.next_request = 0u;
    st.last_request = 0u;
    st.last_script = 0u;
    st.last_payload = 0u;
    st.last_stage = 0u;
}

FAKE_CORE_EXPORT int VISE_CALL vise_core_get_story_script_api_v1(void* out_api, uint32_t api_size)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    if (!st.story_enabled || !out_api ||
        api_size < offsetof(vise_story_script_api_v1, ctx) + sizeof(void*)) {
        return 0;
    }
    vise_story_script_api_v1 live{};
    live.size = st.story_api_size;
    live.version = st.story_version;
    live.ctx = &st;
    live.inspect = &story_inspect;
    live.inspect_type = &story_inspect_type;
    live.list_types = &story_list_types;
    live.launch = &story_launch;
    live.status = &story_status;
    const uint32_t max_copy = std::min<uint32_t>(api_size, static_cast<uint32_t>(sizeof(live)));
    const uint32_t copy_bytes = std::min<uint32_t>(max_copy, live.size);
    std::memcpy(out_api, &live, copy_bytes);
    std::memcpy(out_api, &copy_bytes, sizeof(copy_bytes));
    return 1;
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_set_story_config(int enabled, uint32_t api_size,
                                                           uint32_t version)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.story_enabled = enabled != 0;
    st.story_api_size = api_size;
    st.story_version = version;
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_seed_story_program(uint32_t script, uint32_t entry_hash,
                                                             uint32_t pc, uint32_t argc,
                                                             uint64_t type_hash, uint32_t local_index,
                                                             uint32_t kind, uint32_t flags,
                                                             uint16_t payload_size, int has_ctor)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    FakeCoreState::StoryProgram* program = nullptr;
    for (auto& entry : st.programs) {
        if (entry.first == script)
            program = &entry.second;
    }
    if (!program) {
        st.programs.push_back({script, {}});
        program = &st.programs.back().second;
    }
    if (entry_hash != 0u)
        program->entries.push_back(vise_story_entry_v1{entry_hash, pc, argc});
    if (type_hash != 0u) {
        vise_story_type_v1 type{};
        type.type_hash = type_hash;
        type.program_hash = script;
        type.local_index = local_index;
        type.kind = kind;
        type.flags = flags;
        type.payload_size = payload_size;
        type.has_ctor = has_ctor ? 1 : 0;
        type.is_value = (flags & 0x1Cu) ? 1 : 0;
        program->types.push_back(type);
    }
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_set_story_outcome(int launch_result, int status_result,
                                                            uint32_t thread_id)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.launch_result = static_cast<vise_story_result>(launch_result);
    st.status_result = static_cast<vise_story_result>(status_result);
    st.status_thread = thread_id;
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_story_last_script(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return st.last_script;
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_story_last_payload(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return st.last_payload;
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_story_last_stage(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return st.last_stage;
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_set_modshop_config(int enabled, int available,
                                                             uint32_t api_size, uint32_t version,
                                                             const char* status_text)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.modshop_enabled = enabled != 0;
    st.modshop_available = available != 0;
    st.modshop_api_size = api_size;
    st.modshop_version = version;
    st.modshop_status = status_text ? status_text : "ready";
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_set_durability_config(int enabled, int available,
                                                                uint32_t api_size, uint32_t version,
                                                                int vehicle_dent_mode)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.durability_enabled = enabled != 0;
    st.durability_available = available != 0;
    st.durability_api_size = api_size;
    st.durability_version = version;
    st.vehicle_dent_mode = vehicle_dent_mode;
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_seed_declarative_part(
    const char* id, const char* mod_id, uint32_t item_hash, uint32_t part_hash, uint32_t shop_hash,
    uint32_t price, float strength, int installed)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    MockPart mp{};
    mp.id = id ? id : "";
    mp.mod_id = mod_id ? mod_id : "";
    mp.owner_tag = 0u;
    mp.item_hash = item_hash;
    mp.part_hash = part_hash;
    mp.shop_hash = shop_hash != 0u ? shop_hash : vise::core::kModShopCarShop;
    mp.price = price;
    mp.has_price = true;
    mp.strength = strength;
    mp.has_strength = strength > 0.0f;
    mp.dent_scale = 0.25f;
    mp.coverage = 0.6f;
    mp.installed = installed != 0;
    mp.reason = installed != 0 ? "" : "offline";
    st.parts.push_back(std::move(mp));
    if (item_hash != 0u)
        st.live_prices.emplace_back(item_hash, price);
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_seed_declarative_rule(const char* id, float min_s,
                                                                float max_s, float dent_scale)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.rules.push_back(MockRule{0u, id ? id : "", min_s, max_s, dent_scale});
}

FAKE_CORE_EXPORT void VISE_CALL fake_core_set_durability_counters(
    uint64_t crashes, uint64_t dents_applied, uint64_t dents_suppressed, uint64_t glass_hits,
    uint64_t glass_kept, uint64_t ejections, uint64_t ejections_blocked)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    st.crashes = crashes;
    st.dents_applied = dents_applied;
    st.dents_suppressed = dents_suppressed;
    st.glass_hits = glass_hits;
    st.glass_kept = glass_kept;
    st.ejections = ejections;
    st.ejections_blocked = ejections_blocked;
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_modshop_part_count(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return static_cast<uint32_t>(st.parts.size());
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_modshop_clear_owner_calls(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return st.modshop_clear_owner_calls;
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_durability_rule_count(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return static_cast<uint32_t>(st.rules.size());
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_durability_glass_owners(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return static_cast<uint32_t>(st.glass_owners.size());
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_durability_windscreen_owners(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return static_cast<uint32_t>(st.windscreen_owners.size());
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_durability_vehicle_override_count(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return static_cast<uint32_t>(st.vehicle_overrides.size());
}

FAKE_CORE_EXPORT uint32_t VISE_CALL fake_core_durability_clear_owner_calls(void)
{
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    return st.durability_clear_owner_calls;
}

FAKE_CORE_EXPORT float VISE_CALL fake_core_durability_rule_dent_scale(const char* id)
{
    if (!id)
        return -1.0f;
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    const std::string_view key(id);
    for (const auto& r : st.rules) {
        if (r.id == key)
            return r.dent_scale;
    }
    return -1.0f;
}

FAKE_CORE_EXPORT int32_t VISE_CALL fake_core_modshop_part_price(const char* id)
{
    if (!id)
        return -1;
    auto& st = state();
    std::lock_guard<std::mutex> lock(st.mutex);
    const std::string_view key(id);
    for (const auto& p : st.parts) {
        if (p.id == key && p.has_price)
            return static_cast<int32_t>(p.price);
    }
    return -1;
}

} // extern "C"
