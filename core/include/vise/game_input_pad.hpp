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
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string_view>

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

// vise.ini `game_input_fallback`.
//   automatic: read the title GameInput snapshot when SDL3 and XInput have no
//     pad, unless native_input.dll (JF Native Keyboard and Mouse) is loaded or
//     owns GameInputCreate. That module delivers a virtual pad through
//     GameInput; a second GetCurrentReading steals those presses.
//   on: always read, even when native_input.dll is loaded.
//   off: never call GameInputCreate or GetCurrentReading.
enum class GameInputFallbackMode : std::uint8_t {
    automatic = 0,
    on = 1,
    off = 2,
};

// One slot per module. vise_core.dll and vise-luau.asi each compile this
// header, so the atomic is not process-wide. core pins the vise.ini value.
// A module that has not pinned adopts core's export on each read.
struct GameInputFallbackSlot {
    std::atomic<std::uint8_t> mode{static_cast<std::uint8_t>(GameInputFallbackMode::automatic)};
    std::atomic<std::uint8_t> pinned{0};
};

inline GameInputFallbackSlot& game_input_fallback_slot() noexcept
{
    static GameInputFallbackSlot slot;
    return slot;
}

inline void set_game_input_fallback_mode(GameInputFallbackMode mode) noexcept
{
    auto& slot = game_input_fallback_slot();
    slot.mode.store(static_cast<std::uint8_t>(mode), std::memory_order_release);
    slot.pinned.store(1u, std::memory_order_release);
}

[[nodiscard]] inline GameInputFallbackMode game_input_fallback_mode() noexcept
{
    return static_cast<GameInputFallbackMode>(
        game_input_fallback_slot().mode.load(std::memory_order_acquire));
}

using GameInputNativeInputProbe = bool (*)() noexcept;

inline std::atomic<GameInputNativeInputProbe>& game_input_native_input_probe() noexcept
{
    static std::atomic<GameInputNativeInputProbe> probe{nullptr};
    return probe;
}

inline void set_game_input_native_input_probe_for_tests(GameInputNativeInputProbe probe) noexcept
{
    game_input_native_input_probe().store(probe, std::memory_order_release);
}

inline constexpr uint64_t kGameInputRetryBackoffMs = 500u;

using GameInputClockFn = uint64_t (*)() noexcept;

inline std::atomic<GameInputClockFn>& game_input_clock_override() noexcept
{
    static std::atomic<GameInputClockFn> clock_fn{nullptr};
    return clock_fn;
}

inline void set_game_input_clock_for_tests(GameInputClockFn fn) noexcept
{
    game_input_clock_override().store(fn, std::memory_order_release);
}

[[nodiscard]] constexpr bool game_input_fallback_should_query(GameInputFallbackMode mode,
                                                             bool native_input_blocks) noexcept
{
    if (mode == GameInputFallbackMode::off)
        return false;
    if (mode == GameInputFallbackMode::on)
        return true;
    return !native_input_blocks;
}

[[nodiscard]] constexpr const char* game_input_fallback_mode_name(GameInputFallbackMode mode) noexcept
{
    if (mode == GameInputFallbackMode::on)
        return "on";
    if (mode == GameInputFallbackMode::off)
        return "off";
    return "auto";
}

[[nodiscard]] constexpr const char* game_input_fallback_native_input_notice() noexcept
{
    return "GameInput fallback skipped: native_input.dll (JF Native Keyboard and Mouse) is loaded. "
           "An extra GetCurrentReading steals its virtual pad (prompt presses, safe cracking, bag "
           "stowing) and can page the phone with Ctrl/Shift. Set game_input_fallback = on in "
           "vise.ini to force the fallback.";
}

[[nodiscard]] constexpr unsigned char game_input_ascii_lower(unsigned char c) noexcept
{
    if (c >= static_cast<unsigned char>('A') && c <= static_cast<unsigned char>('Z'))
        return static_cast<unsigned char>(c - static_cast<unsigned char>('A') +
                                           static_cast<unsigned char>('a'));
    return c;
}

[[nodiscard]] constexpr bool game_input_ascii_ieq(std::string_view a, std::string_view b) noexcept
{
    if (a.size() != b.size())
        return false;
    for (std::size_t i = 0u; i < a.size(); ++i) {
        if (game_input_ascii_lower(static_cast<unsigned char>(a[i])) !=
            game_input_ascii_lower(static_cast<unsigned char>(b[i])))
            return false;
    }
    return true;
}

// Accepts auto/automatic, on/true/yes/1, off/false/no/0. On failure `out` is unchanged.
[[nodiscard]] constexpr bool game_input_fallback_from_text(std::string_view text,
                                                          GameInputFallbackMode& out) noexcept
{
    while (!text.empty() && (text.front() == ' ' || text.front() == '\t'))
        text.remove_prefix(1u);
    while (!text.empty() &&
           (text.back() == ' ' || text.back() == '\t' || text.back() == '\r'))
        text.remove_suffix(1u);
    if (game_input_ascii_ieq(text, "auto") || game_input_ascii_ieq(text, "automatic")) {
        out = GameInputFallbackMode::automatic;
        return true;
    }
    if (game_input_ascii_ieq(text, "on") || game_input_ascii_ieq(text, "true") ||
        game_input_ascii_ieq(text, "yes") || game_input_ascii_ieq(text, "1")) {
        out = GameInputFallbackMode::on;
        return true;
    }
    if (game_input_ascii_ieq(text, "off") || game_input_ascii_ieq(text, "false") ||
        game_input_ascii_ieq(text, "no") || game_input_ascii_ieq(text, "0")) {
        out = GameInputFallbackMode::off;
        return true;
    }
    return false;
}

inline void adopt_game_input_fallback_from_core() noexcept
{
    if (game_input_fallback_slot().pinned.load(std::memory_order_acquire) != 0u)
        return;
#ifdef _WIN32
    using ModeFn = int(__cdecl*)();
    static std::atomic<ModeFn> cached{nullptr};
    ModeFn fn = cached.load(std::memory_order_acquire);
    if (fn == nullptr) {
        if (HMODULE core = ::GetModuleHandleW(L"vise_core.dll"))
            fn = reinterpret_cast<ModeFn>(::GetProcAddress(core, "vise_core_game_input_fallback_mode"));
        if (fn != nullptr)
            cached.store(fn, std::memory_order_release);
    }
    if (fn != nullptr) {
        const int mode = fn();
        if (mode >= 0 && mode <= 2)
            game_input_fallback_slot().mode.store(static_cast<std::uint8_t>(mode),
                                                  std::memory_order_release);
    }
#endif
}

inline void note_game_input_fallback_suppressed() noexcept
{
#ifdef _WIN32
    using NoteFn = void(__cdecl*)();
    static std::atomic<NoteFn> cached{nullptr};
    NoteFn fn = cached.load(std::memory_order_acquire);
    if (fn == nullptr) {
        if (HMODULE core = ::GetModuleHandleW(L"vise_core.dll"))
            fn = reinterpret_cast<NoteFn>(
                ::GetProcAddress(core, "vise_core_note_game_input_fallback_suppressed"));
        if (fn != nullptr)
            cached.store(fn, std::memory_order_release);
    }
    if (fn != nullptr) {
        fn();
        return;
    }
#endif
    static std::atomic<std::uint8_t> once{0};
    if (once.exchange(1u, std::memory_order_acq_rel) != 0u)
        return;
}

#ifdef _WIN32

namespace game_input_detail {

inline std::atomic<uint64_t>& virtual_query_counter() noexcept
{
    static std::atomic<uint64_t> count{0u};
    return count;
}

inline std::atomic<void*>& test_create_fn_slot() noexcept
{
    static std::atomic<void*> fn{nullptr};
    return fn;
}

inline std::atomic<void*>& cached_create_fn_slot() noexcept
{
    static std::atomic<void*> fn{nullptr};
    return fn;
}

inline std::atomic<void*>& cached_input_object_slot() noexcept
{
    static std::atomic<void*> obj{nullptr};
    return obj;
}

inline uint64_t monotonic_ms() noexcept
{
    if (const GameInputClockFn override_fn =
            game_input_clock_override().load(std::memory_order_acquire))
        return override_fn();
    return ::GetTickCount64();
}

inline bool rva_in_image(uint32_t rva, uint64_t size) noexcept
{
    return rva != 0u && static_cast<uint64_t>(rva) < size;
}

inline bool readable_memory(const void* address, size_t bytes) noexcept
{
    if (address == nullptr || bytes == 0u)
        return false;
    virtual_query_counter().fetch_add(1u, std::memory_order_relaxed);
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
    if (address == nullptr)
        return false;
    virtual_query_counter().fetch_add(1u, std::memory_order_relaxed);
    MEMORY_BASIC_INFORMATION info{};
    if (VirtualQuery(address, &info, sizeof(info)) == 0u)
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
    if (void* const injected = test_create_fn_slot().load(std::memory_order_acquire))
        return injected;
    auto& cached = cached_create_fn_slot();
    void* fn = cached.load(std::memory_order_acquire);
    if (fn != nullptr)
        return fn;
    void* const found = find_game_input_create(image_base);
    if (found != nullptr)
        cached.store(found, std::memory_order_release);
    return found;
}

inline void release_unknown(void* object) noexcept
{
    if (object == nullptr)
        return;
    void** const vtable = static_cast<void**>(read_pointer(object));
    void* const release_slot = read_vtable_slot(vtable, 2u);
    if (release_slot == nullptr || !executable_memory(release_slot))
        return;
    using ReleaseFn = uint32_t(WINAPI*)(void*);
    reinterpret_cast<ReleaseFn>(release_slot)(object);
}

inline bool path_basename_is_native_input(const wchar_t* path) noexcept
{
    if (path == nullptr || path[0] == L'\0')
        return false;
    const wchar_t* base = path;
    for (const wchar_t* cursor = path; *cursor != L'\0'; ++cursor) {
        if (*cursor == L'\\' || *cursor == L'/')
            base = cursor + 1;
    }
    return ::_wcsicmp(base, L"native_input.dll") == 0;
}

inline bool create_fn_owned_by_native_input(void* create_fn) noexcept
{
    if (create_fn == nullptr)
        return false;
    HMODULE owner = nullptr;
    if (::GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                 GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                             reinterpret_cast<LPCWSTR>(create_fn), &owner) == 0 ||
        owner == nullptr)
        return false;
    wchar_t path[4096]{};
    const DWORD copied = ::GetModuleFileNameW(owner, path, 4096u);
    if (copied == 0u || copied >= 4096u)
        return false;
    return path_basename_is_native_input(path);
}

// Present stays cached. Absent is rechecked about every 64 polls so a module
// that loads after the first miss is still noticed. A test probe replaces this.
inline bool native_input_blocks_fallback(uint64_t image_base) noexcept
{
    if (const GameInputNativeInputProbe probe =
            game_input_native_input_probe().load(std::memory_order_acquire))
        return probe();

    static std::atomic<std::uint8_t> state{0u}; // 0 unknown, 1 absent, 2 present
    static std::atomic<std::uint32_t> absent_polls{0u};
    const std::uint8_t known = state.load(std::memory_order_acquire);
    if (known == 2u)
        return true;
    if (known == 1u) {
        const std::uint32_t poll = absent_polls.fetch_add(1u, std::memory_order_relaxed);
        if ((poll % 64u) != 0u)
            return false;
    }

    bool present = ::GetModuleHandleW(L"native_input.dll") != nullptr;
    if (!present) {
        if (void* const create_fn = game_input_create_fn(image_base))
            present = create_fn_owned_by_native_input(create_fn);
    }
    state.store(present ? 2u : 1u, std::memory_order_release);
    return present;
}

inline void* input_object(uint64_t image_base) noexcept
{
    auto& cached = cached_input_object_slot();
    void* object = cached.load(std::memory_order_acquire);
    if (object != nullptr)
        return object;
    void* const create_addr = game_input_create_fn(image_base);
    if (create_addr == nullptr)
        return nullptr;
    using CreateFn = int32_t(WINAPI*)(void**);
    const auto create = reinterpret_cast<CreateFn>(create_addr);
    void* made = nullptr;
    const int32_t created = create(&made);
    if (created < 0 || made == nullptr) {
        if (made != nullptr)
            release_unknown(made);
        return nullptr;
    }
    if (!readable_memory(made, sizeof(void*)))
        return nullptr;
    void* expected = nullptr;
    if (!cached.compare_exchange_strong(expected, made, std::memory_order_acq_rel)) {
        release_unknown(made);
        return expected;
    }
    return made;
}

struct ValidatedInputVtable {
    void* object = nullptr;
    void** vtable = nullptr;
    void* current_slot = nullptr;
};

struct ValidatedReadingVtable {
    void** vtable = nullptr;
    void* release_slot = nullptr;
    void* get_device_slot = nullptr;
    void* gamepad_slot = nullptr;
};

struct GameInputRuntime {
    SRWLOCK lock = SRWLOCK_INIT;
    void* device = nullptr;
    ValidatedInputVtable input_vt{};
    ValidatedReadingVtable reading_vt{};
    uint64_t next_retry_ms = 0u;
    bool backoff_active = false;
};

inline GameInputRuntime& game_input_runtime() noexcept
{
    static GameInputRuntime runtime;
    return runtime;
}

} // namespace game_input_detail

[[nodiscard]] inline uint64_t game_input_virtual_query_count_for_tests() noexcept
{
    return game_input_detail::virtual_query_counter().load(std::memory_order_acquire);
}

inline void reset_game_input_state_for_tests() noexcept
{
    auto& rt = game_input_detail::game_input_runtime();
    AcquireSRWLockExclusive(&rt.lock);
    void* const held = rt.device;
    rt.device = nullptr;
    rt.input_vt = {};
    rt.reading_vt = {};
    rt.next_retry_ms = 0u;
    rt.backoff_active = false;
    ReleaseSRWLockExclusive(&rt.lock);
    game_input_detail::release_unknown(held);
    void* const obj =
        game_input_detail::cached_input_object_slot().exchange(nullptr, std::memory_order_acq_rel);
    game_input_detail::release_unknown(obj);
    game_input_detail::cached_create_fn_slot().store(nullptr, std::memory_order_release);
    game_input_detail::virtual_query_counter().store(0u, std::memory_order_release);
}

inline void set_game_input_create_for_tests(void* create_fn) noexcept
{
    game_input_detail::test_create_fn_slot().store(create_fn, std::memory_order_release);
    reset_game_input_state_for_tests();
}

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
    adopt_game_input_fallback_from_core();
    // First answering gamepad. A null device filter returns whichever device
    // wrote last, so a later poll can see a different pad's release.
    auto& rt = game_input_detail::game_input_runtime();
    const auto drop_device = [&rt](bool clear_backoff) noexcept {
        AcquireSRWLockExclusive(&rt.lock);
        void* const held = rt.device;
        rt.device = nullptr;
        if (clear_backoff) {
            rt.backoff_active = false;
            rt.next_retry_ms = 0u;
        }
        ReleaseSRWLockExclusive(&rt.lock);
        game_input_detail::release_unknown(held);
    };

    const GameInputFallbackMode mode = game_input_fallback_mode();
    if (mode == GameInputFallbackMode::off) {
        drop_device(true);
        return false;
    }

    const uint64_t now_ms = game_input_detail::monotonic_ms();
    {
        AcquireSRWLockExclusive(&rt.lock);
        const bool throttled = rt.backoff_active && now_ms < rt.next_retry_ms;
        ReleaseSRWLockExclusive(&rt.lock);
        if (throttled)
            return false;
    }

    if (mode == GameInputFallbackMode::automatic &&
        game_input_detail::native_input_blocks_fallback(image_base)) {
        note_game_input_fallback_suppressed();
        drop_device(true);
        return false;
    }

    void* const object = game_input_detail::input_object(image_base);
    if (object == nullptr) {
        AcquireSRWLockExclusive(&rt.lock);
        void* const held = rt.device;
        rt.device = nullptr;
        rt.backoff_active = true;
        rt.next_retry_ms = now_ms + kGameInputRetryBackoffMs;
        ReleaseSRWLockExclusive(&rt.lock);
        game_input_detail::release_unknown(held);
        return false;
    }

    AcquireSRWLockExclusive(&rt.lock);
    void** vtable = nullptr;
    if (rt.input_vt.object == object && rt.input_vt.vtable != nullptr &&
        rt.input_vt.current_slot != nullptr) {
        // Object was validated readable when cached; re-validate only if pointer or vtable changed.
        std::memcpy(&vtable, object, sizeof(vtable));
    }
    if (rt.input_vt.object != object || rt.input_vt.vtable != vtable ||
        rt.input_vt.current_slot == nullptr) {
        vtable = static_cast<void**>(game_input_detail::read_pointer(object));
        void* const slot = game_input_detail::read_vtable_slot(vtable, 4u);
        if (slot == nullptr || !game_input_detail::executable_memory(slot)) {
            rt.input_vt = {};
            rt.backoff_active = true;
            rt.next_retry_ms = now_ms + kGameInputRetryBackoffMs;
            ReleaseSRWLockExclusive(&rt.lock);
            return false;
        }
        rt.input_vt = {object, vtable, slot};
    }

    using CurrentReadingFn = int32_t(WINAPI*)(void*, uint32_t, const void*, void**);
    const auto current = reinterpret_cast<CurrentReadingFn>(rt.input_vt.current_slot);
    constexpr uint32_t game_input_kind_gamepad = 0x00040000u;
    void* reading = nullptr;
    const int32_t hr = current(object, game_input_kind_gamepad, rt.device, &reading);
    if (hr < 0 || reading == nullptr) {
        void* const disconnected = rt.device;
        rt.device = nullptr;
        rt.backoff_active = true;
        rt.next_retry_ms = now_ms + kGameInputRetryBackoffMs;
        ReleaseSRWLockExclusive(&rt.lock);
        if (reading != nullptr)
            game_input_detail::release_unknown(reading);
        game_input_detail::release_unknown(disconnected);
        return false;
    }

    void** reading_vtable = nullptr;
    if (reinterpret_cast<uintptr_t>(reading) >= 0x10000u)
        std::memcpy(&reading_vtable, reading, sizeof(reading_vtable));

    if (reading_vtable == nullptr || rt.reading_vt.vtable != reading_vtable) {
        void** const verified_vt =
            static_cast<void**>(game_input_detail::read_pointer(reading));
        if (verified_vt != nullptr) {
            void* const rel = game_input_detail::read_vtable_slot(verified_vt, 2u);
            void* const dev = game_input_detail::read_vtable_slot(verified_vt, 6u);
            void* const pad = game_input_detail::read_vtable_slot(verified_vt, 22u);
            rt.reading_vt.vtable = verified_vt;
            rt.reading_vt.release_slot =
                (rel != nullptr && game_input_detail::executable_memory(rel)) ? rel : nullptr;
            rt.reading_vt.get_device_slot =
                (dev != nullptr && game_input_detail::executable_memory(dev)) ? dev : nullptr;
            rt.reading_vt.gamepad_slot =
                (pad != nullptr && game_input_detail::executable_memory(pad)) ? pad : nullptr;
            reading_vtable = verified_vt;
        } else {
            reading_vtable = nullptr;
        }
    }

    if (rt.device == nullptr && reading_vtable != nullptr &&
        rt.reading_vt.get_device_slot != nullptr) {
        using GetDeviceFn = void(WINAPI*)(void*, void**);
        void* found = nullptr;
        reinterpret_cast<GetDeviceFn>(rt.reading_vt.get_device_slot)(reading, &found);
        if (found != nullptr)
            rt.device = found;
    }

    bool ok = false;
    if (reading_vtable != nullptr && rt.reading_vt.gamepad_slot != nullptr) {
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
        const auto get_gamepad = reinterpret_cast<GamepadStateFn>(rt.reading_vt.gamepad_slot);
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

    if (reading_vtable != nullptr && rt.reading_vt.release_slot != nullptr) {
        using ReleaseFn = uint32_t(WINAPI*)(void*);
        reinterpret_cast<ReleaseFn>(rt.reading_vt.release_slot)(reading);
    } else {
        game_input_detail::release_unknown(reading);
    }

    if (ok) {
        rt.backoff_active = false;
        rt.next_retry_ms = 0u;
    } else {
        rt.backoff_active = true;
        rt.next_retry_ms = now_ms + kGameInputRetryBackoffMs;
    }
    ReleaseSRWLockExclusive(&rt.lock);
    return ok;
}

#else // !_WIN32

[[nodiscard]] inline uint64_t game_input_virtual_query_count_for_tests() noexcept
{
    return 0u;
}

inline void reset_game_input_state_for_tests() noexcept
{
}

inline void set_game_input_create_for_tests(void* create_fn) noexcept
{
    (void)create_fn;
}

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

inline bool read_game_input_pad(uint64_t image_base, GameInputPadState& out) noexcept
{
    (void)image_base;
    out = GameInputPadState{};
    adopt_game_input_fallback_from_core();
    const GameInputFallbackMode mode = game_input_fallback_mode();
    if (mode == GameInputFallbackMode::off)
        return false;
    if (mode == GameInputFallbackMode::automatic) {
        if (const GameInputNativeInputProbe probe =
                game_input_native_input_probe().load(std::memory_order_acquire)) {
            if (probe()) {
                note_game_input_fallback_suppressed();
                return false;
            }
        }
    }
    return false;
}

#endif

} // namespace vise::core
