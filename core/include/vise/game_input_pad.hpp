#pragma once

// Reads the title's own GameInput device snapshot.
//
// The title imports `GameInput.dll` ordinal 1 (`GameInputCreate`). VODKA's
// larp-hle binds that slot to its in-process bridge, which joins every pad the
// runner feeds the title: XInput, SDL, and the native PlayStation HID path that
// owns DualSense adaptive triggers. Reading this snapshot therefore works for
// controllers no XInput/SDL query can see, without taking the pad away from the
// runner.
//
// Call from the game thread only. The bridge's object and devices live for the
// process lifetime; a reading obtained here is released again before return.

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#  define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#  define NOMINMAX
#endif
#include <windows.h>
#endif

namespace vise::core {

#ifdef _WIN32

namespace game_input_detail {

inline bool rva_in_image(uint32_t rva, uint64_t size) noexcept
{
    return rva != 0u && static_cast<uint64_t>(rva) < size;
}

inline bool readable_memory(const void* address, size_t bytes) noexcept
{
    if (address == nullptr || bytes == 0u)
        return false;
    MEMORY_BASIC_INFORMATION info{};
    if (VirtualQuery(address, &info, sizeof(info)) == 0u)
        return false;
    if (info.State != MEM_COMMIT || (info.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0u)
        return false;
    const uintptr_t start = reinterpret_cast<uintptr_t>(info.BaseAddress);
    const uintptr_t end = start + info.RegionSize;
    const uintptr_t at = reinterpret_cast<uintptr_t>(address);
    return at >= start && at < end && end - at >= bytes;
}

inline void* read_pointer(const void* address) noexcept
{
    if (!readable_memory(address, sizeof(void*)))
        return nullptr;
    void* value = nullptr;
    std::memcpy(&value, address, sizeof(value));
    return value;
}

inline void* read_vtable_slot(void** vtable, size_t slot) noexcept
{
    if (vtable == nullptr || slot > 0x1000u)
        return nullptr;
    return read_pointer(reinterpret_cast<const uint8_t*>(vtable) + slot * sizeof(void*));
}

inline bool executable_memory(const void* address) noexcept
{
    MEMORY_BASIC_INFORMATION info{};
    if (address == nullptr || VirtualQuery(address, &info, sizeof(info)) == 0u)
        return false;
    if (info.State != MEM_COMMIT || (info.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0u)
        return false;
    constexpr DWORD execute =
        PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    return (info.Protect & execute) != 0u;
}

inline bool region_readable(const uint8_t* base, uint64_t size, uint64_t offset,
                            uint64_t bytes) noexcept
{
    return base != nullptr && offset <= size && bytes <= size - offset &&
           readable_memory(base + offset, static_cast<size_t>(bytes));
}

inline bool ascii_name_equals(const uint8_t* base, uint64_t size, uint32_t rva,
                              const char* expected) noexcept
{
    if (!rva_in_image(rva, size) || expected == nullptr)
        return false;
    const uint8_t* text = base + rva;
    const size_t limit = static_cast<size_t>(
        (size - static_cast<uint64_t>(rva)) < 128u ? (size - static_cast<uint64_t>(rva)) : 128u);
    size_t i = 0u;
    for (; i < limit; ++i) {
        unsigned char a = text[i];
        unsigned char b = static_cast<unsigned char>(expected[i]);
        if (b == 0u)
            return a == 0u;
        if (a >= 'A' && a <= 'Z')
            a = static_cast<unsigned char>(a - 'A' + 'a');
        if (b >= 'A' && b <= 'Z')
            b = static_cast<unsigned char>(b - 'A' + 'a');
        if (a != b)
            return false;
    }
    return false;
}

inline bool plausible_descriptor(const uint8_t* base, uint64_t size,
                                 const IMAGE_IMPORT_DESCRIPTOR& desc) noexcept
{
    return rva_in_image(desc.Name, size) && rva_in_image(desc.OriginalFirstThunk, size) &&
           rva_in_image(desc.FirstThunk, size) &&
           region_readable(base, size, desc.OriginalFirstThunk, sizeof(IMAGE_THUNK_DATA64)) &&
           region_readable(base, size, desc.FirstThunk, sizeof(IMAGE_THUNK_DATA64));
}

inline bool descriptor_is_game_input(const uint8_t* base, uint64_t size,
                                     const IMAGE_IMPORT_DESCRIPTOR& desc) noexcept
{
    return ascii_name_equals(base, size, desc.Name, "GameInput.dll");
}

inline void* bound_game_input_create(const uint8_t* base, uint64_t size,
                                     const IMAGE_IMPORT_DESCRIPTOR& desc) noexcept
{
    const uint64_t names_rva = desc.OriginalFirstThunk;
    const uint64_t iat_rva = desc.FirstThunk;
    constexpr uint32_t max_thunks = 4096u;
    for (uint32_t i = 0u; i < max_thunks; ++i) {
        const uint64_t names_off = names_rva + static_cast<uint64_t>(i) * sizeof(IMAGE_THUNK_DATA64);
        const uint64_t iat_off = iat_rva + static_cast<uint64_t>(i) * sizeof(IMAGE_THUNK_DATA64);
        if (names_off > size || sizeof(IMAGE_THUNK_DATA64) > size - names_off ||
            iat_off > size || sizeof(IMAGE_THUNK_DATA64) > size - iat_off)
            return nullptr;
        IMAGE_THUNK_DATA64 thunk{};
        IMAGE_THUNK_DATA64 slot{};
        std::memcpy(&thunk, base + names_off, sizeof(thunk));
        std::memcpy(&slot, base + iat_off, sizeof(slot));
        if (thunk.u1.AddressOfData == 0u)
            return nullptr;
        const uint64_t address = thunk.u1.AddressOfData;
        bool matches = false;
        if (IMAGE_SNAP_BY_ORDINAL64(address)) {
            matches = IMAGE_ORDINAL64(address) == 1u;
        } else {
            const uint64_t name_rva = address & 0x7FFFFFFFFFFFFFFFull;
            constexpr uint32_t hint = 2u;
            if (name_rva >= static_cast<uint64_t>(hint) + 1u &&
                name_rva - hint < size)
                matches = ascii_name_equals(base, size, static_cast<uint32_t>(name_rva), "GameInputCreate");
        }
        if (!matches)
            continue;
        void* const bound = reinterpret_cast<void*>(static_cast<uintptr_t>(slot.u1.Function));
        return executable_memory(bound) ? bound : nullptr;
    }
    return nullptr;
}

inline void* find_game_input_create(uint64_t image_base) noexcept
{
    if (image_base == 0u)
        return nullptr;
    const auto* base = reinterpret_cast<const uint8_t*>(static_cast<uintptr_t>(image_base));
    if (!readable_memory(base, sizeof(IMAGE_DOS_HEADER)))
        return nullptr;
    IMAGE_DOS_HEADER dos{};
    std::memcpy(&dos, base, sizeof(dos));
    if (dos.e_magic != IMAGE_DOS_SIGNATURE || dos.e_lfanew < static_cast<LONG>(sizeof(dos)) ||
        dos.e_lfanew > 0x1000000)
        return nullptr;
    const uint64_t pe_off = static_cast<uint64_t>(static_cast<uint32_t>(dos.e_lfanew));
    if (!region_readable(base, pe_off + sizeof(IMAGE_NT_HEADERS64), pe_off,
                         sizeof(IMAGE_NT_HEADERS64)))
        return nullptr;
    IMAGE_NT_HEADERS64 nt{};
    std::memcpy(&nt, base + pe_off, sizeof(nt));
    if (nt.Signature != IMAGE_NT_SIGNATURE ||
        nt.OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC)
        return nullptr;
    const uint64_t size = nt.OptionalHeader.SizeOfImage;
    if (size < pe_off + sizeof(IMAGE_NT_HEADERS64))
        return nullptr;
    const auto& dir = nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!rva_in_image(dir.VirtualAddress, size))
        return nullptr;
    const auto* first = reinterpret_cast<const IMAGE_IMPORT_DESCRIPTOR*>(
        base + static_cast<uint64_t>(dir.VirtualAddress));
    if (!readable_memory(first, sizeof(IMAGE_IMPORT_DESCRIPTOR)))
        return nullptr;
    IMAGE_IMPORT_DESCRIPTOR head{};
    std::memcpy(&head, first, sizeof(head));
    constexpr int max_descriptors = 1024;
    if (head.Name != 0u) {
        for (int i = 0; i < max_descriptors; ++i) {
            const uint64_t off = static_cast<uint64_t>(dir.VirtualAddress) +
                                 static_cast<uint64_t>(i) * sizeof(IMAGE_IMPORT_DESCRIPTOR);
            if (!region_readable(base, size, off, sizeof(IMAGE_IMPORT_DESCRIPTOR)))
                break;
            IMAGE_IMPORT_DESCRIPTOR desc{};
            std::memcpy(&desc, base + off, sizeof(desc));
            if (!plausible_descriptor(base, size, desc))
                break;
            if (descriptor_is_game_input(base, size, desc))
                return bound_game_input_create(base, size, desc);
        }
        return nullptr;
    }
    // A runtimes that maps the title itself moves the import directory to the
    // table's empty terminator (larp-loader): walk the descriptors before it.
    for (int i = 1; i <= max_descriptors; ++i) {
        const uint64_t offset = static_cast<uint64_t>(dir.VirtualAddress);
        const uint64_t step = static_cast<uint64_t>(i) * sizeof(IMAGE_IMPORT_DESCRIPTOR);
        if (step > offset)
            break;
        const uint64_t off = offset - step;
        if (!region_readable(base, size, off, sizeof(IMAGE_IMPORT_DESCRIPTOR)))
            break;
        IMAGE_IMPORT_DESCRIPTOR desc{};
        std::memcpy(&desc, base + off, sizeof(desc));
        if (!plausible_descriptor(base, size, desc))
            break;
        if (descriptor_is_game_input(base, size, desc))
            return bound_game_input_create(base, size, desc);
    }
    return nullptr;
}

inline void* game_input_create_fn(uint64_t image_base) noexcept
{
    static std::atomic<void*> cached{nullptr};
    void* fn = cached.load(std::memory_order_acquire);
    if (fn != nullptr)
        return fn;
    void* const found = find_game_input_create(image_base);
    if (found != nullptr)
        cached.store(found, std::memory_order_release);
    return found;
}

inline void* input_object(uint64_t image_base) noexcept
{
    static std::atomic<void*> cached{nullptr};
    void* object = cached.load(std::memory_order_acquire);
    if (object != nullptr)
        return object;
    void* const create_addr = game_input_create_fn(image_base);
    if (create_addr == nullptr)
        return nullptr;
    using CreateFn = int32_t(WINAPI*)(void**);
    const auto create = reinterpret_cast<CreateFn>(create_addr);
    void* made = nullptr;
    if (create(&made) < 0 || made == nullptr)
        return nullptr;
    cached.store(made, std::memory_order_release);
    return made;
}

} // namespace game_input_detail

// Documented GameInputGamepadState (28 bytes).
struct GameInputPadState {
    bool connected = false;
    uint32_t buttons = 0u; // GameInputGamepadButtons bits (A=0x4, B=0x8, DPadUp=0x40, ...)
    float left_trigger = 0.0f;  // 0..1
    float right_trigger = 0.0f; // 0..1
    float left_x = 0.0f;        // -1..1, right positive
    float left_y = 0.0f;        // -1..1, up positive
    float right_x = 0.0f;       // -1..1, right positive
    float right_y = 0.0f;       // -1..1, up positive
};

inline bool read_game_input_pad(uint64_t image_base, GameInputPadState& out) noexcept
{
    out = GameInputPadState{};
    void* const object = game_input_detail::input_object(image_base);
    if (object == nullptr)
        return false;
    void** const vtable = static_cast<void**>(game_input_detail::read_pointer(object));
    void* const current_slot = game_input_detail::read_vtable_slot(vtable, 4u);
    if (current_slot == nullptr || !game_input_detail::executable_memory(current_slot))
        return false;

    using CurrentReadingFn = int32_t(WINAPI*)(void*, uint32_t, const void*, void**);
    const auto current = reinterpret_cast<CurrentReadingFn>(current_slot);
    constexpr uint32_t game_input_kind_gamepad = 0x00040000u;
    void* reading = nullptr;
    if (current(object, game_input_kind_gamepad, nullptr, &reading) < 0 || reading == nullptr)
        return false;

    void** const reading_vtable = static_cast<void**>(game_input_detail::read_pointer(reading));
    bool ok = false;
    void* const gamepad_slot = game_input_detail::read_vtable_slot(reading_vtable, 22u);
    if (gamepad_slot != nullptr && game_input_detail::executable_memory(gamepad_slot)) {
        struct RawGamepad {
            uint32_t buttons;
            float left_trigger;
            float right_trigger;
            float left_x;
            float left_y;
            float right_x;
            float right_y;
        };
        static_assert(sizeof(RawGamepad) == 28u);
        RawGamepad raw{};
        using GamepadStateFn = bool(WINAPI*)(void*, RawGamepad*);
        const auto get_gamepad = reinterpret_cast<GamepadStateFn>(gamepad_slot);
        if (get_gamepad(reading, &raw)) {
            out.connected = true;
            out.buttons = raw.buttons;
            out.left_trigger = raw.left_trigger;
            out.right_trigger = raw.right_trigger;
            out.left_x = raw.left_x;
            out.left_y = raw.left_y;
            out.right_x = raw.right_x;
            out.right_y = raw.right_y;
            ok = true;
        }
    }
    void* const release_slot = game_input_detail::read_vtable_slot(reading_vtable, 2u);
    if (release_slot != nullptr && game_input_detail::executable_memory(release_slot)) {
        using ReleaseFn = uint32_t(WINAPI*)(void*);
        reinterpret_cast<ReleaseFn>(release_slot)(reading);
    }
    return ok;
}

#else // !_WIN32

struct GameInputPadState {
    bool connected = false;
    uint32_t buttons = 0u;
    float left_trigger = 0.0f;
    float right_trigger = 0.0f;
    float left_x = 0.0f;
    float left_y = 0.0f;
    float right_x = 0.0f;
    float right_y = 0.0f;
};

inline bool read_game_input_pad(uint64_t, GameInputPadState& out) noexcept
{
    out = GameInputPadState{};
    return false;
}

#endif

} // namespace vise::core
