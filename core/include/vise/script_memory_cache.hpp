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
};

// Positive VirtualQuery results are hints. Callers must still guard the
// accesses and clear the cache on a fault, since mappings can change.
template <std::size_t Capacity = 32u>
struct ScriptMemoryCache {
    static_assert(Capacity > 0u);
    std::array<ScriptMemoryRegion, Capacity> regions{};
    std::size_t cursor = 0u;

    void clear() noexcept
    {
        regions.fill({});
        cursor = 0u;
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
};

} // namespace vise::core
