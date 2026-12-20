#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

namespace vise::core {

inline constexpr uintptr_t script_max_user_address = 0x00007FFFFFFEFFFFull;

struct ScriptMemoryRegion {
    uintptr_t base = 0u;
    uintptr_t end = 0u;
    bool readable = false;
    bool executable = false;
    // 0 when the caller does not care which allocation the pages belong to.
    uintptr_t allocation = 0u;
};

// Positive VirtualQuery results are hints. Callers must still guard the
// accesses and clear the cache on a fault, since mappings can change.
// Unreadable results are not stored: a later commit has to be visible.
template <std::size_t Capacity = 32u>
struct ScriptMemoryCache {
    static_assert(Capacity > 0u);

    struct SpanHint {
        uintptr_t address = 0u;
        std::size_t max = 0u;
        std::size_t length = 0u;
        uintptr_t allocation = 0u;
        bool covers_max = false;
        bool valid = false;
    };

    std::array<ScriptMemoryRegion, Capacity> regions{};
    std::size_t cursor = 0u;
    std::array<SpanHint, 4u> spans{};
    std::size_t span_cursor = 0u;

    void clear() noexcept
    {
        regions.fill({});
        cursor = 0u;
        spans.fill({});
        span_cursor = 0u;
    }

    template <typename Query>
    bool contains(uintptr_t address, std::size_t size, bool executable, Query&& query) noexcept
    {
        if (address < 0x10000u || address > script_max_user_address || size == 0u ||
            size > script_max_user_address + 1u - address)
            return false;
        const uintptr_t end = address + size;
        const auto permits = [=](const ScriptMemoryRegion& region) {
            return address >= region.base && end <= region.end &&
                   (executable ? region.executable : region.readable);
        };
        for (const auto& region : regions) {
            if (permits(region))
                return true;
        }
        ScriptMemoryRegion region{};
        if (!query(address, region) || !permits(region))
            return false;
        regions[cursor] = region;
        cursor = (cursor + 1u) % regions.size();
        return true;
    }

    // Readable bytes from `address`, at most `max`, stopping at the first gap
    // or a different allocation. A run that already covers `max` is reused
    // with no further query. A shorter run is reused until `refresh_frontier`
    // is set, so a known hole is not queried on every call.
    template <typename Query>
    std::size_t readable_span(uintptr_t address, std::size_t max, bool refresh_frontier,
                              Query&& query) noexcept
    {
        if (address < 0x10000u || address > script_max_user_address || max == 0u ||
            max > script_max_user_address + 1u - address)
            return 0u;

        const auto extend = [&](uintptr_t start, std::size_t already, uintptr_t& allocation) noexcept {
            uintptr_t at = start + already;
            const uintptr_t end = start + max;
            bool have_allocation = allocation != 0u;
            while (at < end) {
                ScriptMemoryRegion region{};
                bool found = false;
                for (const auto& cached : regions) {
                    if (cached.readable && at >= cached.base && at < cached.end) {
                        region = cached;
                        found = true;
                        break;
                    }
                }
                if (!found) {
                    ScriptMemoryRegion probed{};
                    if (!query(at, probed) || !probed.readable || at < probed.base || at >= probed.end)
                        break;
                    regions[cursor] = probed;
                    cursor = (cursor + 1u) % regions.size();
                    region = probed;
                }
                if (region.allocation != 0u) {
                    if (!have_allocation) {
                        allocation = region.allocation;
                        have_allocation = true;
                    } else if (region.allocation != allocation) {
                        break;
                    }
                }
                if (region.end <= at)
                    break;
                at = region.end < end ? region.end : end;
            }
            return static_cast<std::size_t>(at - start);
        };

        for (auto& hint : spans) {
            if (!hint.valid || hint.address != address || hint.max != max)
                continue;
            if (hint.covers_max || !refresh_frontier)
                return hint.length;
            hint.length = extend(address, hint.length, hint.allocation);
            hint.covers_max = hint.length == max;
            return hint.length;
        }

        uintptr_t allocation = 0u;
        SpanHint hint;
        hint.address = address;
        hint.max = max;
        hint.length = extend(address, 0u, allocation);
        hint.allocation = allocation;
        hint.covers_max = hint.length == max;
        hint.valid = true;
        spans[span_cursor] = hint;
        span_cursor = (span_cursor + 1u) % spans.size();
        return hint.length;
    }
};

} // namespace vise::core
