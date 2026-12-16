#include <vise/story_flow.hpp>

#include <vise/fault_guard.hpp>
#include <vise/save_blob.hpp>
#include <vise_natives.hpp>

#include "story_flow_layout.hpp"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <string>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <intrin.h>
#endif

namespace vise::core {

namespace {

using story::FlowStatus;
using namespace std::chrono_literals;

constexpr auto teardown = 30s;
constexpr auto request_timeout = 5s;
#if defined(_WIN32)
constexpr auto jump_timeout = 5min;
using namespace story_flow_layout;

// Story controller and VM layout from ViceHook v0.9.1 src/flow.cpp,
// src/patterns.cpp and the linked jumpcall research. See docs/licenses/vicehook.txt.
constexpr uintptr_t young_heap_size = 0x200000u;
constexpr uintptr_t header_mask = 0x00FFFFFFFFFFFFFFull;
constexpr uint32_t jason = 0x072B3FF4u;
constexpr uint32_t lucia = 0xD058819Fu;
constexpr uint32_t shared_program = 0x08D17348u;
constexpr uint32_t story_program = 0x17CA1D94u;
constexpr uint32_t story_modes = 0x0E8E47D1u;
constexpr uint32_t collections_program = 0xB6CB0CEBu;
constexpr uint32_t start_flow = 0x38B381u;
constexpr uint32_t stop_flow = 0x38B3B8u;
constexpr uint32_t is_running = 0x38B3EDu;
constexpr uint32_t jump_flow = 0x7BC90Eu;
constexpr uint32_t make_comparer = 0x3426Cu;
constexpr uint32_t set_add = 0x1EFC10u;

template <class T>
T read(uintptr_t at)
{
    T value{};
    std::memcpy(&value, reinterpret_cast<const void*>(at), sizeof(value));
    return value;
}

bool readable(uintptr_t at, size_t size) noexcept
{
    MEMORY_BASIC_INFORMATION region{};
    if (at < 0x10000u || at + size < at ||
        !VirtualQuery(reinterpret_cast<const void*>(at), &region, sizeof(region)) ||
        region.State != MEM_COMMIT || (region.Protect & PAGE_GUARD) != 0u ||
        (region.Protect & 0xEEu) == 0u)
        return false;
    return at + size <= reinterpret_cast<uintptr_t>(region.BaseAddress) + region.RegionSize;
}

uintptr_t imported(uintptr_t program, uint32_t hash)
{
    if (!readable(program, 0x150u))
        return 0;
    const auto count = read<uint32_t>(program + 0x144u);
    const auto table = read<uintptr_t>(program + 0x148u);
    if (count > 512 || !readable(table, 24u * count))
        return 0;
    for (uint32_t i = 0; i < count; ++i) {
        const auto entry = table + 24u * i;
        if (read<uint32_t>(entry + 8u) == hash) {
            const auto imported_program = read<uintptr_t>(entry);
            if (readable(imported_program, 0x150u) &&
                read<uint32_t>(imported_program + 0x10u) == hash)
                return imported_program;
        }
    }
    return 0;
}

uintptr_t type_record(uintptr_t program, uint32_t index)
{
    const auto types = read<uintptr_t>(program + 0x30u);
    const auto record = types + 0x88ull * index;
    if (!types || !readable(record, 0x88u) ||
        read<uint32_t>(record + 0x1Cu) != index || read<uintptr_t>(record + 0x50u) != program)
        return 0;
    return record;
}

bool has_type(uintptr_t object, uintptr_t type)
{
    return type && readable(object, sizeof(uintptr_t)) &&
           (read<uintptr_t>(object) & header_mask) == type;
}

bool dictionary_has_node(uintptr_t dictionary, uint32_t node)
{
    if (!readable(dictionary, 0x2Au))
        return false;
    const auto type = read<uintptr_t>(dictionary) & header_mask;
    if (!readable(type, 0x38u) || read<uint32_t>(type + 0x34u) != 0x8000004Au)
        return false;
    const auto entries = read<uintptr_t>(dictionary + 0x10u);
    const auto count = read<uint32_t>(dictionary + 0x18u);
    const auto key_offset = read<uint8_t>(dictionary + 0x29u);
    if (count > 100000u || !readable(entries, 0x28u))
        return false;
    const auto stride = read<uint32_t>(entries + 0x10u);
    if (key_offset < 8u || key_offset + 4u > stride || stride > 64u ||
        !readable(entries + 0x28u, static_cast<size_t>(stride) * count))
        return false;
    for (uint32_t i = 0; i < count; ++i) {
        const auto entry = entries + 0x28u + static_cast<uintptr_t>(stride) * i;
        if (read<int32_t>(entry) >= 0 && read<uint32_t>(entry + key_offset) == node)
            return true;
    }
    return false;
}

struct RuntimeTypes {
    uintptr_t controller;
    uintptr_t runner;
    uintptr_t api;
    uintptr_t store;
    uintptr_t service;
    uintptr_t content_store;
    uintptr_t context;
    uintptr_t provider;
};

bool valid_controller(uintptr_t object, const RuntimeTypes& types)
{
    return has_type(object, types.controller) && readable(object, 57u) &&
           has_type(read<uintptr_t>(object + 8u), types.api) &&
           has_type(read<uintptr_t>(object + 16u), types.runner) &&
           has_type(read<uintptr_t>(object + 32u), types.store);
}

struct HeapObjects {
    uintptr_t controller = 0;
    bool duplicate = false;
    bool store_ready = false;
};

void scan_heap(uintptr_t start, uintptr_t& budget, const RuntimeTypes& types, HeapObjects& found)
{
    if (!start || !types.controller)
        return;
    MEMORY_BASIC_INFORMATION initial{};
    if (!VirtualQuery(reinterpret_cast<const void*>(start), &initial, sizeof(initial)))
        return;
    for (auto at = reinterpret_cast<uintptr_t>(initial.AllocationBase); budget != 0;) {
        MEMORY_BASIC_INFORMATION region{};
        if (!VirtualQuery(reinterpret_cast<const void*>(at), &region, sizeof(region)) ||
            region.AllocationBase != initial.AllocationBase)
            return;
        const auto region_end = reinterpret_cast<uintptr_t>(region.BaseAddress) + region.RegionSize;
        if (region.State == MEM_COMMIT && !(region.Protect & PAGE_GUARD) &&
            (region.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE))) {
            const auto size = std::min(region_end - at, budget);
            budget -= size;
            const auto limit = at + size;
            for (auto object = at; object + 8u <= limit; object += 8u) {
                const auto type = read<uintptr_t>(object) & header_mask;
                if (type == types.controller && valid_controller(object, types)) {
                    const auto runner = read<uintptr_t>(object + 16u);
                    if (!readable(runner, 0x21u) || !read<uint8_t>(runner + 0x20u))
                        continue;
                    const auto context = read<uintptr_t>(runner + 8u);
                    if (!has_type(context, types.context) || !readable(context, 0x18u) ||
                        !has_type(read<uintptr_t>(context + 0x10u), types.provider))
                        continue;
                    found.duplicate |= found.controller != 0 && found.controller != object;
                    found.controller = object;
                } else if (type == types.service && object + 69u <= limit &&
                           read<uint8_t>(object + 68u) == 0) {
                    const auto store = read<uintptr_t>(object + 24u);
                    found.store_ready |= has_type(store, types.content_store) &&
                                         readable(store, 37u) && read<uint8_t>(store + 36u) != 0;
                }
            }
        }
        at = region_end;
    }
}

struct VmFunction {
    uint32_t offset;
    uint32_t padding;
    uintptr_t program;
};

using ScriptCall = void (*)(uintptr_t, VmFunction*, uint32_t, const uint64_t*, uint64_t*, uint32_t);
using NewObject = void (*)(uintptr_t*, uintptr_t);

struct VmCall {
    uintptr_t image;
    uintptr_t thread;
    bool entered = false;
    bool failed = false;

    bool call(uintptr_t program, uint32_t offset, std::initializer_list<uint64_t> args,
              uint64_t* result = nullptr)
    {
        if (offset >= read<uint32_t>(program + 0xF8u))
            return false;
        VmFunction function{offset, 0, program};
        uint64_t ignored = 0;
        const auto state = reinterpret_cast<volatile uint8_t*>(thread + 0x10u);
        const uint8_t before = *state;
        entered = true;
        *state = 1u;
        reinterpret_cast<ScriptCall>(image + script_call_rva)(
            thread, &function, static_cast<uint32_t>(args.size()), args.begin(),
            result ? result : &ignored, result ? 1u : 0u);
        failed = *state != 2u;
        *state = before;
        return !failed;
    }
};
#endif

} // namespace

#if defined(_WIN32)
struct StoryFlow::Tick {
    StoryFlow& flow;
    uintptr_t thread;
    VmCall vm;
    uint8_t original_vm_state = 0;
};
#endif

void StoryFlow::resolve(void* user)
{
    auto& flow = *static_cast<StoryFlow*>(user);
#if defined(_WIN32)
    const auto resolve_rip = [&](uintptr_t address, std::size_t operand) {
        return address + operand + sizeof(int32_t) + read<int32_t>(address + operand);
    };
    const auto setter = flow.image_ + flag_setter_rva;
    if (mission_setter_matches(reinterpret_cast<const uint8_t*>(setter))) {
        const auto cmp = resolve_rip(setter, 2u);
        if (cmp == resolve_rip(setter, 10u) && readable(cmp, 1u))
            flow.mission_flag_ = cmp;
    }
    const auto* vm = reinterpret_cast<const uint8_t*>(flow.image_ + script_call_rva);
    const auto* allocator = reinterpret_cast<const uint8_t*>(flow.image_ + new_object_rva);
    const auto gc = flow.image_ + new_object_rva + gc_check_offset;
    if (vm_call_matches(vm) && allocator_matches(allocator) &&
        gc_check_matches(reinterpret_cast<const uint8_t*>(gc))) {
        const auto young = resolve_rip(gc, 3u);
        const auto old = resolve_rip(gc, 39u);
        if (young == flow.image_ + young_heap_rva && old == flow.image_ + old_heap_rva &&
            readable(young, sizeof(uintptr_t)) && readable(old, sizeof(uintptr_t))) {
            flow.young_heap_ = young;
            flow.old_heap_ = old;
        }
    }
#else
    (void)flow;
#endif
}

void StoryFlow::install(uintptr_t image, NativeRegistry& natives, bool script_dispatch, Log log)
{
    image_ = image;
    natives_ = &natives;
    log_ = log;
    const bool resolved = !invoke_guarded(resolve, this).faulted;
    if (!resolved)
        mission_flag_ = 0;
    jump_supported_ = script_dispatch && mission_flag_ && young_heap_ && old_heap_ && resolved;

    const auto offer = [&](uint64_t hash, NativeHandler handler, const char* name,
                           const char* reason) {
        const bool registered = natives.register_native(hash, handler, this, name) == VISE_OK;
        if (log_) {
            const auto message = std::string(name) + (registered && !reason ? " ready" :
                std::string(" unavailable (") + (registered ? reason : "registration failed") + ")");
            log_(!registered || reason, message.c_str());
        }
    };
    const char* jump_reason = jump_supported_ ? nullptr :
        !script_dispatch ? "script-thread hook not installed" : "story VM or mission flag did not resolve";
    offer(story::mission_active_hash, active_native, "VISE::_IS_MISSION_ACTIVE",
          mission_flag_ ? nullptr : "mission flag did not resolve");
    offer(story::flow_run_hash, run_native, "VISE::_FLOW_RUN", jump_reason);
    offer(story::flow_status_hash, status_native, "VISE::_FLOW_STATUS", jump_reason);
    offer(story::save_write_count_hash, save_writes_native, "VISE::_STORY_SAVE_WRITE_COUNT",
          save_blob_installed() ? nullptr : "story save tracking is inactive");
}

bool StoryFlow::read_mission_flag(bool& active) noexcept
{
    struct Probe { uintptr_t flag; bool active; } probe{mission_flag_, false};
    if (!mission_flag_ || invoke_guarded([](void* user) {
            auto& data = *static_cast<Probe*>(user);
            data.active = *reinterpret_cast<const volatile uint8_t*>(data.flag) != 0u;
        }, &probe).faulted)
        return false;
    active = probe.active;
    return true;
}

bool StoryFlow::update_mission_flag(Clock::time_point now, bool& active) noexcept
{
    if (!read_mission_flag(active))
        return false;
    if (mission_was_active_ && !active)
        cooldown_until_ = now + teardown;
    mission_was_active_ = active;
    return true;
}

void StoryFlow::sample_mission_flag() noexcept
{
    if (!mission_flag_)
        return;
    std::unique_lock lock(mutex_, std::try_to_lock);
    if (!lock.owns_lock())
        return;
    bool active = false;
    (void)update_mission_flag(Clock::now(), active);
}

void StoryFlow::finish(FlowStatus result) noexcept
{
    status_ = result;
    pending_.store(false, std::memory_order_release);
    if (controller_)
        cooldown_until_ = Clock::now() + teardown;
    controller_ = 0;
}

void StoryFlow::expire_request(Clock::time_point now) noexcept
{
    if (pending_.load(std::memory_order_relaxed) && now >= deadline_) {
        if (log_)
            log_(true, waiting_for_);
        finish(FlowStatus::unavailable);
    }
}

vise_status_t VISE_CALL StoryFlow::run_native(void* user, NativeCallContext& ctx) noexcept
{
    if (ctx.arg_count != 1 || ctx.arg_u64(0) > UINT32_MAX)
        return VISE_ERR_INVALID_ARG;
    const auto node = static_cast<uint32_t>(ctx.arg_u64(0));
    if (!story::find(node))
        return VISE_ERR_NOT_FOUND;

    auto& flow = *static_cast<StoryFlow*>(user);
    std::unique_lock lock(flow.mutex_, std::try_to_lock);
    if (!lock.owns_lock())
        return VISE_ERR_UNAVAILABLE;
    const auto now = Clock::now();
    flow.expire_request(now);
    bool active = false;
    if (!flow.jump_supported_ || flow.vm_faulted_ || !flow.update_mission_flag(now, active))
        return VISE_ERR_UNAVAILABLE;
    if (active || now < flow.cooldown_until_ || flow.pending_.load(std::memory_order_relaxed)) {
        ctx.set_return_i32(0);
        return VISE_OK;
    }
    flow.node_ = node;
    flow.status_ = FlowStatus::queued;
    flow.deadline_ = now + request_timeout;
    flow.next_poll_ = {};
    flow.waiting_for_ = "Story Flow: no story interpreter visit before deadline";
    flow.pending_.store(true, std::memory_order_release);
    ctx.set_return_i32(1);
    return VISE_OK;
}

vise_status_t VISE_CALL StoryFlow::active_native(void* user, NativeCallContext& ctx) noexcept
{
    if (ctx.arg_count != 0)
        return VISE_ERR_INVALID_ARG;
    auto& flow = *static_cast<StoryFlow*>(user);
    std::unique_lock lock(flow.mutex_, std::try_to_lock);
    bool active = false;
    if (!lock.owns_lock() || !flow.update_mission_flag(Clock::now(), active))
        return VISE_ERR_UNAVAILABLE;
    ctx.set_return_i32(active || flow.status_ == FlowStatus::running ? 1 : 0);
    return VISE_OK;
}

vise_status_t VISE_CALL StoryFlow::status_native(void* user, NativeCallContext& ctx) noexcept
{
    if (ctx.arg_count != 0)
        return VISE_ERR_INVALID_ARG;
    auto& flow = *static_cast<StoryFlow*>(user);
    std::unique_lock lock(flow.mutex_, std::try_to_lock);
    if (!lock.owns_lock() || !flow.jump_supported_)
        return VISE_ERR_UNAVAILABLE;
    flow.expire_request(Clock::now());
    ctx.set_return_u64(flow.node_);
    ctx.set_return_i32(static_cast<int32_t>(flow.status_), 1);
    return VISE_OK;
}

vise_status_t VISE_CALL StoryFlow::save_writes_native(void*, NativeCallContext& ctx) noexcept
{
    if (ctx.arg_count != 0)
        return VISE_ERR_INVALID_ARG;
    if (!save_blob_installed())
        return VISE_ERR_UNAVAILABLE;
    ctx.set_return_u64(save_blob_story_write_count());
    return VISE_OK;
}

void StoryFlow::tick(uintptr_t thread) noexcept
{
#if defined(_WIN32)
    if (!pending_.load(std::memory_order_acquire) || !thread)
        return;
    std::unique_lock lock(mutex_, std::try_to_lock);
    if (!lock.owns_lock())
        return;
    const auto now = Clock::now();
    expire_request(now);
    if (!pending_.load(std::memory_order_relaxed) || now < next_poll_)
        return;

    Tick call{*this, thread, {image_, thread, false, false}, 0};
    const auto report = invoke_guarded(run_on_story_thread, &call);
    if (report.faulted || call.vm.failed) {
        if (call.vm.entered) {
            (void)invoke_guarded([](void* user) {
                auto& tick = *static_cast<Tick*>(user);
                *reinterpret_cast<volatile uint8_t*>(tick.thread + 0x10u) = tick.original_vm_state;
            }, &call);
        }
        if (call.vm.entered)
            vm_faulted_ = true;
        if (log_)
            log_(true, call.vm.entered ? "Story Flow: VM call did not complete" :
                                       "Story Flow: fault while probing the script context");
        finish(FlowStatus::faulted);
    }
#else
    (void)thread;
#endif
}

void StoryFlow::run_on_story_thread(void* user)
{
#if defined(_WIN32)
    auto& tick = *static_cast<Tick*>(user);
    auto& flow = tick.flow;
    if (!readable(tick.thread, 0x98u) || read<uint8_t>(tick.thread + 0x10u) != 1u)
        return;
    const auto root = read<uintptr_t>(tick.thread + 0x20u);
    const auto story = imported(root, story_program);
    const auto shared = imported(root, shared_program);
    if (!story || !shared || !imported(root, story_modes))
        return;

    const auto slots = static_cast<uintptr_t>(__readgsqword(0x58));
    const auto block = [&](uint32_t slot) -> uintptr_t {
        const auto address = slots + slot * sizeof(uintptr_t);
        if (!readable(address, sizeof(uintptr_t)))
            return 0;
        const auto candidate = read<uintptr_t>(address);
        return readable(candidate + 0x1470u, 16u) &&
               read<uintptr_t>(candidate + 0x1478u) == tick.thread ? candidate : 0;
    };
    const auto tls = find_story_tls(read<uint32_t>(flow.image_ + tls_index_rva), block);
    if (!tls) {
        flow.waiting_for_ = "Story Flow: story interpreter visited without its VM TLS block";
        return;
    }
    const auto now = Clock::now();
    flow.next_poll_ = now + 100ms;
    tick.original_vm_state = read<uint8_t>(tick.thread + 0x10u);

    const RuntimeTypes types{type_record(shared, 17881), type_record(shared, 15749),
                             type_record(shared, 3830), type_record(story, 3869),
                             type_record(shared, 7817), type_record(shared, 11823),
                             type_record(shared, 19552), type_record(shared, 14843)};
    if (flow.status_ == FlowStatus::running) {
        if (!valid_controller(flow.controller_, types)) {
            flow.finish(FlowStatus::unavailable);
            return;
        }
        if (read<uint8_t>(flow.controller_ + 56u) != 0)
            return;
        uint64_t running = 0;
        if (!tick.vm.call(shared, is_running, {flow.controller_}, &running))
            return;
        const auto runner = read<uintptr_t>(flow.controller_ + 16u);
        const auto context = read<uintptr_t>(runner + 8u);
        if (running == 0) {
            (void)tick.vm.call(shared, start_flow, {flow.controller_});
            if (flow.log_)
                flow.log_(true, "Story Flow blocked (completion): flow stopped after jump; restarted flow");
            flow.finish(FlowStatus::blocked);
        } else {
            const bool arrived = has_type(context, type_record(shared, 19552)) &&
                readable(context, 0x28u) &&
                (dictionary_has_node(read<uintptr_t>(context + 0x18u), flow.node_) ||
                 dictionary_has_node(read<uintptr_t>(context + 0x20u), flow.node_));
            if (!arrived && flow.log_)
                flow.log_(true, "Story Flow blocked (completion): target node not present in active or finished flow sets");
            flow.finish(arrived ? FlowStatus::completed : FlowStatus::blocked);
        }
        return;
    }

    bool active = false;
    // PLAYER::_GET_PLAYER_CHARACTER_HASH (0x04500A90 -> 0x004B0330) expects the
    // single-player slot index 0 (PLAYER::PLAYER_ID returns a 64-bit object pointer).
    NativeCallContext player{};
    player.push_i32(0);
    NativeCallContext saving{};
    const auto player_status = flow.natives_->invoke(natives::PLAYER::_GET_PLAYER_CHARACTER_HASH, player);
    const auto save_status = flow.natives_->invoke(natives::MISC::_IS_SAVE_IN_PROGRESS, saving);
    const auto character = static_cast<uint32_t>(player.returns[0]);
    const char* block_reason = nullptr;
    std::string block_detail;
    if (!flow.update_mission_flag(now, active)) {
        block_reason = "mission flag is unreadable";
    } else if (active) {
        block_reason = "mission is active";
    } else if (now < flow.cooldown_until_) {
        block_reason = "mission teardown cooldown is active";
    } else if (player_status != VISE_OK) {
        block_detail = "PLAYER::_GET_PLAYER_CHARACTER_HASH failed (status=" +
                       std::to_string(static_cast<int>(player_status)) + ")";
        block_reason = block_detail.c_str();
    } else if (character != jason && character != lucia) {
        char buf[96]{};
        std::snprintf(buf, sizeof(buf),
                      "unexpected player character hash 0x%08X (expected Jason or Lucia)", character);
        block_detail = buf;
        block_reason = block_detail.c_str();
    } else if (save_status == VISE_OK && saving.returns[0] != 0) {
        block_reason = "save is in progress";
    }
    if (block_reason) {
        if (flow.log_) {
            const auto msg = std::string("Story Flow blocked (preflight): ") + block_reason;
            flow.log_(true, msg.c_str());
        }
        flow.finish(FlowStatus::blocked);
        return;
    }
    const auto collections = imported(shared, collections_program);
    if (!collections || imported(root, collections_program) != collections) {
        flow.waiting_for_ = "Story Flow: collections program is not linked into the story VM";
        return;
    }
    if (read<uint32_t>(shared + 0xF8u) <= jump_flow ||
        read<uint32_t>(collections + 0xF8u) <= set_add) {
        flow.waiting_for_ = "Story Flow: the linked VM programs lack the expected flow functions";
        return;
    }
    const auto set_type = type_record(collections, 8699);
    const auto heap = read<uintptr_t>(tls + 0x1470u);
    const auto gc_count = heap + 0x3978u;
    if (!set_type || read<uint64_t>(set_type + 0x10u) != 0xCA428A12394DDACCull ||
        read<int32_t>(set_type + 0x6Cu) < 0 || !heap || !readable(gc_count, 8u)) {
        flow.waiting_for_ = "Story Flow: the VM heap or target set type is not ready";
        return;
    }

    const auto young = read<uintptr_t>(flow.young_heap_);
    const auto old = read<uintptr_t>(flow.old_heap_);
    HeapObjects objects{};
    uintptr_t budget = 1u << 30;
    scan_heap(old, budget, types, objects);
    if (young != old)
        scan_heap(young, budget, types, objects);
    if (!objects.controller || objects.duplicate) {
        flow.waiting_for_ = "Story Flow: could not identify a unique active story controller";
        return;
    }
    if (!objects.store_ready) {
        flow.waiting_for_ = "Story Flow: content store is not ready";
        return;
    }
    const auto controller = objects.controller;
    const auto runner = read<uintptr_t>(controller + 16u);
    if (!readable(runner, 0x21u) || read<uint8_t>(runner + 0x20u) == 0 ||
        read<uint8_t>(controller + 56u) != 0) {
        if (flow.log_) {
            const bool busy = read<uint8_t>(controller + 56u) != 0;
            flow.log_(true, busy ? "Story Flow blocked (controller): another flow jump is already in progress"
                                 : "Story Flow blocked (controller): story runner is not ticking");
        }
        flow.finish(FlowStatus::blocked);
        return;
    }

    // Build the target set before stopping the story. These temporary references
    // live in this call only and are discarded if the VM collector has run.
    uintptr_t set = 0;
    tick.vm.entered = true;
    reinterpret_cast<NewObject>(flow.image_ + new_object_rva)(&set, set_type);
    const auto gc_before = read<uint64_t>(gc_count);
    if (set < young || set - young >= young_heap_size || !has_type(set, set_type) || !readable(set, 32u)) {
        flow.finish(FlowStatus::unavailable);
        return;
    }
    uint64_t comparer = 0;
    uint64_t added = 0;
    if (!tick.vm.call(collections, make_comparer, {}, &comparer))
        return;
    if (!comparer || read<uint64_t>(gc_count) != gc_before || !has_type(set, set_type)) {
        flow.finish(FlowStatus::unavailable);
        return;
    }
    struct SetFields { int32_t count, used, free, version; uint64_t comparer; };
    const SetFields fields{0, 0, -1, 0, comparer};
    std::memcpy(reinterpret_cast<void*>(set + 8u), &fields, sizeof(fields));
    if (!tick.vm.call(collections, set_add, {set, flow.node_}, &added))
        return;
    if (!added || read<uint64_t>(gc_count) != gc_before) {
        flow.finish(FlowStatus::unavailable);
        return;
    }

    flow.controller_ = controller;
    uint64_t running = 0;
    uint64_t task = 0;
    if (!tick.vm.call(shared, stop_flow, {controller}) ||
        !tick.vm.call(shared, is_running, {controller}, &running)) {
        if (!tick.vm.failed) {
            (void)tick.vm.call(shared, start_flow, {controller});
            flow.finish(FlowStatus::unavailable);
        }
        return;
    }
    const bool gc_changed = read<uint64_t>(gc_count) != gc_before || !has_type(set, set_type) ||
                            read<uint64_t>(set + 24u) != comparer;
    const bool jump_refused = !running && !gc_changed &&
                              (!tick.vm.call(shared, jump_flow, {controller, set, 30, 0, 1}, &task) || !task);
    if (running || gc_changed || jump_refused) {
        if (!tick.vm.failed) {
            (void)tick.vm.call(shared, start_flow, {controller});
            if (flow.log_) {
                const char* why = running ? "StopFlow left story flow still running"
                                : gc_changed ? "VM GC invalidated target set before Jump"
                                             : "Jump returned no task";
                const auto msg = std::string("Story Flow blocked (jump): ") + why;
                flow.log_(true, msg.c_str());
            }
            flow.finish(FlowStatus::blocked);
        }
        return;
    }
    flow.status_ = FlowStatus::running;
    flow.waiting_for_ = "Story Flow: the story controller did not finish the jump";
    flow.deadline_ = now + jump_timeout;
#else
    (void)user;
#endif
}

} // namespace vise::core
