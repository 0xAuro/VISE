#include <vise/native_tracer.hpp>

#include <algorithm>
#include <chrono>
#include <cstring>
#include <fstream>
#include <iomanip>
#include <iterator>
#include <utility>

namespace vise::core {
namespace {

NativeTracer& tracer(void* ctx) { return *static_cast<NativeTracer*>(ctx); }

void write_name(std::ostream& out, const char* name)
{
    for (; *name; ++name) {
        const auto ch = static_cast<unsigned char>(*name);
        if (ch < 32)
            out << "\\u00" << std::hex << std::setw(2) << unsigned(ch) << std::dec;
        else {
            if (ch == '"' || ch == '\\')
                out << '\\';
            out << *name;
        }
    }
}

void write_event(std::ostream& out, const NativeTracer::Event& e, bool json)
{
    const auto word = [&](uint64_t value) {
        if (json)
            out << '"';
        out << "0x" << std::hex << std::setw(16) << value << std::dec;
        if (json)
            out << '"';
    };
    if (json) {
        out << "{\"seq\":" << e.seq << ",\"timestamp_us\":" << e.timestamp_us
            << ",\"source\":" << e.source << ",\"hash\":";
        word(e.hash);
        out << ",\"is_unnamed\":" << e.is_unnamed << ",\"name\":\"";
        write_name(out, e.name);
        out << "\",\"arg_count\":" << e.arg_count << ",\"args\":[";
    } else {
        out << '#' << e.seq << ' ' << e.timestamp_us << "us "
            << (e.source == VISE_NATIVE_TRACE_GAME_SCRIPT ? "GAME_SCRIPT " : "VISE_MOD ");
        word(e.hash);
        out << ' ';
        write_name(out, e.is_unnamed ? "<unnamed>" : e.name);
        out << " argc=" << e.arg_count << " [";
    }
    for (uint32_t i = 0; i < std::min(e.arg_count, 4u); ++i) {
        if (i)
            out << ',';
        word(e.args[i]);
    }
    out << (json ? "],\"result\":" : "] -> ");
    word(e.result);
    out << (json ? "}\n" : "\n");
}

} // namespace

NativeTracer::NativeTracer(uint32_t capacity) : ring_(std::max(capacity, 1u)) {}

void NativeTracer::configure(Names names, std::filesystem::path file, HookControl hook)
{
    std::lock_guard lock(mutex_);
    if (hook_ && hook_ != hook)
        active_ = hook_(false);
    names_ = std::move(names);
    file_ = std::move(file);
    hook_ = hook;
    update_hook();
}

void NativeTracer::update_hook()
{
    if (hook_)
        active_ = hook_(is_enabled() && game_);
}

void NativeTracer::set_enabled(bool enabled)
{
    std::lock_guard lock(mutex_);
    enabled_.store(enabled, std::memory_order_relaxed);
    update_hook();
}

void NativeTracer::set_flags(bool unnamed_only, bool game, bool mods, uint32_t ms)
{
    std::lock_guard lock(mutex_);
    unnamed_only_ = unnamed_only;
    game_ = game;
    mods_ = mods;
    interval_us_ = uint64_t(ms) * 1000;
    update_hook();
}

vise_status_t NativeTracer::add_allow(uint64_t hash) noexcept
{
    try {
        std::lock_guard lock(mutex_);
        allow_.insert(hash);
        return VISE_OK;
    } catch (...) { return VISE_ERR_OUT_OF_MEMORY; }
}

vise_status_t NativeTracer::add_block(uint64_t hash) noexcept
{
    try {
        std::lock_guard lock(mutex_);
        block_.insert(hash);
        return VISE_OK;
    } catch (...) { return VISE_ERR_OUT_OF_MEMORY; }
}

void NativeTracer::clear_filters()
{
    std::lock_guard lock(mutex_);
    allow_.clear();
    block_.clear();
}

void NativeTracer::clear_records()
{
    std::lock_guard lock(mutex_);
    hits_ = emitted_ = 0;
    entries_.clear();
}

void NativeTracer::record_event(const Event& input) noexcept
{
    if (!is_enabled())
        return;
    try {
        std::lock_guard lock(mutex_);
        const auto hash = input.hash;
        if (!is_enabled() ||
            !(input.source == VISE_NATIVE_TRACE_GAME_SCRIPT ? game_ :
              input.source == VISE_NATIVE_TRACE_VISE_MOD && mods_) ||
            (!allow_.empty() && !allow_.contains(hash)) || block_.contains(hash))
            return;
        const auto name = names_.find(hash);
        const bool unknown = name == names_.end() || name->second.empty();
        if (unnamed_only_ && !unknown)
            return;

        using namespace std::chrono;
        const auto now = static_cast<uint64_t>(
            duration_cast<microseconds>(steady_clock::now().time_since_epoch()).count());
        auto& entry = entries_[hash];
        auto& s = entry.summary;
        if (!s.hit_count) {
            s.hash = hash;
            s.is_unnamed = unknown;
            if (!unknown) {
                const auto& str = name->second;
                auto len = std::min(str.size(), sizeof(s.name) - 1);
                while (len && len < str.size() && (str[len] & 0xc0) == 0x80)
                    --len;
                std::memcpy(s.name, str.data(), len);
            }
        }
        ++hits_;
        ++s.hit_count;
        s.arg_count = input.arg_count;
        for (uint32_t i = 0; i < 4; ++i)
            s.last_args[i] = i < s.arg_count ? input.args[i] : 0;
        s.last_result = input.result;
        if (s.hit_count > 1 && now - entry.last_emitted < interval_us_)
            return;
        entry.last_emitted = now;
        auto& e = ring_[emitted_ % ring_.size()];
        e.seq = ++emitted_;
        e.timestamp_us = now;
        e.hash = hash;
        e.source = input.source;
        e.arg_count = s.arg_count;
        std::copy_n(s.last_args, 4, e.args);
        e.result = s.last_result;
        e.is_unnamed = s.is_unnamed;
        std::memcpy(e.name, s.name, sizeof(e.name));
    } catch (...) {
        // Allocation failure must never interrupt the caller.
    }
}

vise_native_trace_stats_v1 NativeTracer::stats() const
{
    std::lock_guard lock(mutex_);
    return {hits_, entries_.size(), emitted_, std::min<uint64_t>(emitted_, ring_.size()),
            is_enabled(), active_};
}

void NativeTracer::copy_recent(Event* out, size_t count) const
{
    for (size_t i = 0; i < count; ++i)
        out[i] = ring_[(emitted_ - count + i) % ring_.size()];
}

uint32_t NativeTracer::snapshot_recent(Event* out, uint32_t count) const
{
    if (!out)
        return 0;
    std::lock_guard lock(mutex_);
    count = static_cast<uint32_t>(std::min<uint64_t>({count, emitted_, ring_.size()}));
    copy_recent(out, count);
    return count;
}

uint32_t NativeTracer::snapshot_summary(Summary* out, uint32_t count) const
{
    if (!out || !count)
        return 0;
    std::vector<Summary> rows;
    {
        std::lock_guard lock(mutex_);
        rows.reserve(entries_.size());
        for (const auto& pair : entries_)
            rows.push_back(pair.second.summary);
    }
    count = static_cast<uint32_t>(std::min<size_t>(count, rows.size()));
    std::partial_sort(rows.begin(), rows.begin() + count, rows.end(),
                      [](const Summary& a, const Summary& b) {
        return a.hit_count == b.hit_count ? a.hash < b.hash : a.hit_count > b.hit_count;
    });
    std::copy_n(rows.begin(), count, out);
    return count;
}

vise_status_t NativeTracer::dump_to_file(const char* path, uint32_t format) const noexcept
{
    if (format > VISE_NATIVE_TRACE_JSONL)
        return VISE_ERR_INVALID_ARG;
    try {
        std::vector<Event> events;
        std::filesystem::path file;
        {
            std::lock_guard lock(mutex_);
            file = file_;
            events.resize(static_cast<size_t>(std::min<uint64_t>(emitted_, ring_.size())));
            copy_recent(events.data(), events.size());
        }
        if (path && *path) {
            std::u8string utf8;
            while (*path)
                utf8.push_back(static_cast<char8_t>(*path++));
            file = std::filesystem::path(utf8);
        }
        std::ofstream out(file, std::ios::binary);
        out.imbue(std::locale::classic());
        out << std::setfill('0');
        for (const auto& e : events)
            write_event(out, e, format == VISE_NATIVE_TRACE_JSONL);
        out.close();
        return out ? VISE_OK : VISE_ERR_INTERNAL;
    } catch (...) { return VISE_ERR_INTERNAL; }
}

vise_native_tracer_api_v1 NativeTracer::bridge() noexcept
{
    return {
        sizeof(vise_native_tracer_api_v1), VISE_NATIVE_TRACER_API_VERSION, this,
        [](void* p) -> uint32_t { return tracer(p).is_enabled(); },
        [](void* p, uint32_t on) { tracer(p).set_enabled(on != 0); },
        [](void* p, uint32_t u, uint32_t g, uint32_t m, uint32_t ms) {
            tracer(p).set_flags(u != 0, g != 0, m != 0, ms);
        },
        [](void* p, uint64_t h) { return tracer(p).add_allow(h); },
        [](void* p, uint64_t h) { return tracer(p).add_block(h); },
        [](void* p) { tracer(p).clear_filters(); },
        [](void* p) { tracer(p).clear_records(); },
        [](void* p, vise_native_trace_stats_v1* out) { if (out) *out = tracer(p).stats(); },
        [](void* p, Event* out, uint32_t n) { return tracer(p).snapshot_recent(out, n); },
        [](void* p, Summary* out, uint32_t n) -> uint32_t {
            try { return tracer(p).snapshot_summary(out, n); }
            catch (...) { return 0; }
        },
        [](void* p, const char* path, uint32_t fmt) { return tracer(p).dump_to_file(path, fmt); },
        [](void* p, const Event* e) { if (e) tracer(p).record_event(*e); }
    };
}

} // namespace vise::core
