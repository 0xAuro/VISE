#include "mission_replay.hpp"

#include "scarlett_runtime.hpp"

#include <cstring>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

namespace vise_menu::missions {

namespace {

#if defined(_WIN32)
constexpr uintptr_t kMissionFlagSetterRva        = 0x03E95DE0u; // MISC::SET_MISSION_FLAG core setter
constexpr uintptr_t kLoadedScrProgramsArrayRva   = 0x0AB76980u; // sorted 16B { u32 hash, scrProgram* }
constexpr uintptr_t kLoadedScrProgramsCountRva   = 0x0AB76988u; // u16 count

[[nodiscard]] bool is_readable_range(uintptr_t addr, size_t len) noexcept {
    if (addr < 0x10000u || len == 0u) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    if (VirtualQuery(reinterpret_cast<const void*>(addr), &mbi, sizeof(mbi)) == 0) {
        return false;
    }
    if (mbi.State != MEM_COMMIT) {
        return false;
    }
    const DWORD prot = mbi.Protect & 0xFFu;
    const bool readable =
        prot == PAGE_READONLY || prot == PAGE_READWRITE ||
        prot == PAGE_WRITECOPY || prot == PAGE_EXECUTE_READ ||
        prot == PAGE_EXECUTE_READWRITE || prot == PAGE_EXECUTE_WRITECOPY;
    if (!readable || (mbi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0u) {
        return false;
    }
    const uintptr_t region_end = reinterpret_cast<uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
    return addr + len <= region_end;
}

bool read_mission_flag_seh(uintptr_t setter_addr, bool& out_active) noexcept {
    __try {
        if (!is_readable_range(setter_addr, 15u)) {
            return false;
        }
        const auto* code = reinterpret_cast<const uint8_t*>(setter_addr);
        // Verified 1.0.2.1 pattern: cmp [rip+d], cl; je +6; mov [rip+d], cl; ret
        if (code[0] != 0x38u || code[1] != 0x0Du || code[6] != 0x74u || code[7] != 0x06u ||
            code[8] != 0x88u || code[9] != 0x0Du || code[14] != 0xC3u) {
            return false;
        }
        int32_t cmp_disp = 0;
        int32_t mov_disp = 0;
        std::memcpy(&cmp_disp, code + 2, sizeof(cmp_disp));
        std::memcpy(&mov_disp, code + 10, sizeof(mov_disp));
        const uintptr_t flag_addr = static_cast<uintptr_t>(
            static_cast<int64_t>(setter_addr + 6u) + static_cast<int64_t>(cmp_disp));
        const uintptr_t flag_addr2 = static_cast<uintptr_t>(
            static_cast<int64_t>(setter_addr + 14u) + static_cast<int64_t>(mov_disp));
        if (flag_addr != flag_addr2 || !is_readable_range(flag_addr, 1u)) {
            return false;
        }
        out_active = (*reinterpret_cast<const volatile uint8_t*>(flag_addr) != 0u);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

struct LoadedProgramSlot {
    uint32_t hash;
    uint32_t pad;
    uintptr_t program_ptr;
};
static_assert(sizeof(LoadedProgramSlot) == 16u);

struct ProgramEntryRecord {
    uint32_t hash;
    uint32_t pc;
    uint32_t arg_count;
};
static_assert(sizeof(ProgramEntryRecord) == 12u);

bool inspect_loaded_program_seh(uintptr_t base, uint32_t script_hash, ScriptProgramInfo& out_info) noexcept {
    __try {
        const uintptr_t table_ptr_addr = base + kLoadedScrProgramsArrayRva;
        const uintptr_t count_addr = base + kLoadedScrProgramsCountRva;
        if (!is_readable_range(table_ptr_addr, sizeof(uintptr_t)) ||
            !is_readable_range(count_addr, sizeof(uint16_t))) {
            return false;
        }
        const uintptr_t table_ptr = *reinterpret_cast<const uintptr_t*>(table_ptr_addr);
        const uint16_t count = *reinterpret_cast<const uint16_t*>(count_addr);
        if (table_ptr == 0u || count == 0u || count > 4096u) {
            return false;
        }
        if (!is_readable_range(table_ptr, static_cast<size_t>(count) * sizeof(LoadedProgramSlot))) {
            return false;
        }
        const auto* slots = reinterpret_cast<const LoadedProgramSlot*>(table_ptr);
        uint32_t lo = 0u;
        uint32_t hi = count;
        uintptr_t prog = 0u;
        while (lo < hi) {
            const uint32_t mid = lo + ((hi - lo) >> 1u);
            const uint32_t h = slots[mid].hash;
            if (h == script_hash) {
                prog = slots[mid].program_ptr;
                break;
            }
            if (h < script_hash) {
                lo = mid + 1u;
            } else {
                hi = mid;
            }
        }
        if (prog == 0u || !is_readable_range(prog, 0x108u)) {
            return false;
        }
        const uint32_t hdr_hash = *reinterpret_cast<const uint32_t*>(prog + 0x10u);
        if (hdr_hash != script_hash) {
            return false;
        }
        const uint32_t entry_count = *reinterpret_cast<const uint32_t*>(prog + 0xC8u);
        const uintptr_t entry_table = *reinterpret_cast<const uintptr_t*>(prog + 0x100u);
        out_info.loaded = true;
        out_info.script_hash = hdr_hash;
        out_info.entry_count = entry_count;
        if (entry_count > 0u && entry_count <= 4096u &&
            entry_table != 0u && is_readable_range(entry_table, sizeof(ProgramEntryRecord))) {
            const auto* first = reinterpret_cast<const ProgramEntryRecord*>(entry_table);
            out_info.has_first_entry = true;
            out_info.first_entry_hash = first->hash;
            out_info.first_entry_pc = first->pc;
            out_info.first_entry_arg_count = first->arg_count;
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out_info = {};
        return false;
    }
}
#endif

} // namespace

bool read_mission_flag_1021(bool& out_active) noexcept {
    out_active = false;
#if defined(_WIN32)
    const uintptr_t base = scarlett::game_image_base();
    if (base == 0u || !scarlett::is_exec_rva(kMissionFlagSetterRva)) {
        return false;
    }
    return read_mission_flag_seh(base + kMissionFlagSetterRva, out_active);
#else
    return false;
#endif
}

bool inspect_loaded_script_program_1021(uint32_t script_hash, ScriptProgramInfo& out_info) noexcept {
    out_info = {};
#if defined(_WIN32)
    if (script_hash == 0u) {
        return false;
    }
    const uintptr_t base = scarlett::game_image_base();
    if (base == 0u) {
        return false;
    }
    return inspect_loaded_program_seh(base, script_hash, out_info);
#else
    (void)script_hash;
    return false;
#endif
}

} // namespace vise_menu::missions
