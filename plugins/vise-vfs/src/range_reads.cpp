#include "range_reads.hpp"

#if defined(_WIN32) && (defined(_M_X64) || defined(__x86_64__))
#  define VISE_RANGE_READS_WIN64 1
#  ifndef WIN32_LEAN_AND_MEAN
#    define WIN32_LEAN_AND_MEAN
#  endif
#  ifndef NOMINMAX
#    define NOMINMAX
#  endif
#  include <Windows.h>
#else
#  define VISE_RANGE_READS_WIN64 0
#endif

#include <array>
#include <atomic>
#include <cstring>
#include <cwchar>
#include <map>
#include <mutex>
#include <shared_mutex>
#include <span>
#include <string_view>
#include <tuple>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace vise_vfs::range_reads {

namespace {

namespace br = byte_ranges;

std::mutex g_snapshot_mx;
std::shared_ptr<const br::Snapshot> g_snapshot;
std::atomic<std::uint64_t> g_generation{0u};
std::atomic<bool> g_have_ranges{false};

std::atomic<LogFn> g_log{nullptr};
std::atomic<void*> g_log_user{nullptr};

std::atomic<std::uint64_t> g_file_reads{0u};
std::atomic<std::uint64_t> g_ds_reads{0u};
std::atomic<std::uint64_t> g_ds_bytes{0u};

#if VISE_RANGE_READS_WIN64

std::shared_ptr<const br::Snapshot> snapshot(std::uint64_t* generation = nullptr) {
    std::lock_guard lock(g_snapshot_mx);
    if (generation != nullptr) {
        *generation = g_generation.load(std::memory_order_relaxed);
    }
    return g_snapshot;
}

void log_line(const std::string& line) noexcept {
    const LogFn log = g_log.load(std::memory_order_acquire);
    if (log != nullptr) {
        log(line.c_str(), g_log_user.load(std::memory_order_acquire));
    }
}

// One line per (what, title file) for the session; at most 256 of them.
void log_once(std::string_view what, const std::string& key, const std::string& line) noexcept {
    static std::mutex mx;
    static std::unordered_set<std::string> said;
    try {
        {
            std::lock_guard lock(mx);
            if (said.size() >= 256u || !said.insert(std::string(what) + '\n' + key).second) {
                return;
            }
        }
        log_line(line);
    } catch (...) {
    }
}

std::atomic<int> g_inside{0};

struct Inside {
    Inside() noexcept { g_inside.fetch_add(1, std::memory_order_acq_rel); }
    ~Inside() noexcept { g_inside.fetch_sub(1, std::memory_order_release); }
    Inside(const Inside&) = delete;
    Inside& operator=(const Inside&) = delete;
};

bool readable(const void* p, std::size_t n, bool exec) noexcept {
    if (p == nullptr || n == 0u) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    if (VirtualQuery(p, &mbi, sizeof(mbi)) == 0 || mbi.State != MEM_COMMIT ||
        (mbi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0u) {
        return false;
    }
    if (exec && (mbi.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE |
                                PAGE_EXECUTE_WRITECOPY)) == 0u) {
        return false;
    }
    const auto begin = reinterpret_cast<std::uintptr_t>(p);
    const auto region = reinterpret_cast<std::uintptr_t>(mbi.BaseAddress);
    return begin >= region && n <= mbi.RegionSize - (begin - region);
}

// Another mod can put itself in front of a slot after us and keep calling on to us, so
// this module stays mapped once a hook went in, as the fiDevice hook keeps it.
bool pin_self() noexcept {
    HMODULE self = nullptr;
    return GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                              reinterpret_cast<LPCWSTR>(&pin_self), &self) != 0;
}

bool set_slot(void** slot, void* function) noexcept {
    DWORD protection = 0u;
    if (VirtualProtect(slot, sizeof(*slot), PAGE_READWRITE, &protection) == 0) {
        return false;
    }
    InterlockedExchangePointer(slot, function);
    DWORD ignored = 0u;
    VirtualProtect(slot, sizeof(*slot), protection, &ignored);
    FlushInstructionCache(GetCurrentProcess(), slot, sizeof(*slot));
    return true;
}

// Reading a title file for the stock bytes of a window. vise-vfs' own handles, opened
// read-only and shared, never through the hooked imports.
bool read_stock_window(const br::TitleFile& file, std::uint64_t at, std::span<std::uint8_t> out) noexcept {
    const HANDLE h = CreateFileW(file.path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                 nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) {
        return false;
    }
    std::size_t done = 0u;
    bool ok = true;
    while (done < out.size()) {
        OVERLAPPED place{};
        const std::uint64_t pos = at + done;
        place.Offset = static_cast<DWORD>(pos & 0xFFFFFFFFu);
        place.OffsetHigh = static_cast<DWORD>(pos >> 32u);
        const std::size_t left = out.size() - done;
        const DWORD want = left > (1u << 30) ? (1u << 30) : static_cast<DWORD>(left);
        DWORD got = 0u;
        if (ReadFile(h, out.data() + done, want, &got, &place) == 0 || got == 0u) {
            ok = false;
            break;
        }
        done += got;
    }
    CloseHandle(h);
    return ok;
}

// ---- Win32 file imports ---------------------------------------------------------------------

using CreateFn = decltype(&CreateFileW);
using ReadFn = decltype(&ReadFile);
using CloseFn = decltype(&CloseHandle);

struct Import {
    std::array<void**, 4> slots{};
    std::size_t count = 0u;
    void* original = nullptr;
};

// Fills `out` with the module's import slots for a function of the Win32 file API.
bool find_import(HMODULE module, const char* function, Import& out) noexcept {
    out = Import{};
    auto* const base = reinterpret_cast<std::uint8_t*>(module);
    const auto* const dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    if (!readable(dos, sizeof(*dos), false) || dos->e_magic != IMAGE_DOS_SIGNATURE) {
        return false;
    }
    const auto* const nt = reinterpret_cast<const IMAGE_NT_HEADERS*>(base + dos->e_lfanew);
    if (!readable(nt, sizeof(*nt), false) || nt->Signature != IMAGE_NT_SIGNATURE) {
        return false;
    }
    const auto& directory = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (directory.VirtualAddress == 0u) {
        return false;
    }
    const auto* library = reinterpret_cast<const IMAGE_IMPORT_DESCRIPTOR*>(base + directory.VirtualAddress);
    for (; library->Name != 0u; ++library) {
        const char* const name = reinterpret_cast<const char*>(base + library->Name);
        if (library->OriginalFirstThunk == 0u ||
            (_stricmp(name, "kernel32.dll") != 0 && _stricmp(name, "kernelbase.dll") != 0 &&
             _strnicmp(name, "api-ms-win-core-", 16u) != 0)) {
            continue;
        }
        const auto* names = reinterpret_cast<const IMAGE_THUNK_DATA*>(base + library->OriginalFirstThunk);
        auto* slots = reinterpret_cast<IMAGE_THUNK_DATA*>(base + library->FirstThunk);
        for (; names->u1.AddressOfData != 0u; ++names, ++slots) {
            if (IMAGE_SNAP_BY_ORDINAL(names->u1.Ordinal)) {
                continue;
            }
            const auto* const by_name = reinterpret_cast<const IMAGE_IMPORT_BY_NAME*>(base + names->u1.AddressOfData);
            if (std::strcmp(reinterpret_cast<const char*>(by_name->Name), function) != 0) {
                continue;
            }
            if (out.count == out.slots.size()) {
                return false;
            }
            auto** const slot = reinterpret_cast<void**>(&slots->u1.Function);
            if (out.count != 0u && *slot != out.original) {
                return false;  // led to different places already: another mod is in one of them
            }
            out.original = *slot;
            out.slots[out.count++] = slot;
        }
    }
    return out.count != 0u && out.original != nullptr;
}

bool replace(const Import& import, void* function) noexcept {
    for (std::size_t i = 0; i < import.count; ++i) {
        if (!set_slot(import.slots[i], function)) {
            for (std::size_t k = 0; k < i; ++k) {
                set_slot(import.slots[k], import.original);
            }
            return false;
        }
    }
    return true;
}

// Only where the slot still leads here: another mod may have been put in front since.
void restore(const Import& import, void* function) noexcept {
    for (std::size_t i = 0; i < import.count; ++i) {
        if (*import.slots[i] == function) {
            set_slot(import.slots[i], import.original);
        }
    }
}

// The title image, then the runners that read title files with file code of their own.
constexpr std::size_t kModules = 3u;
constexpr std::array<const wchar_t*, kModules> kRunnerModules = {nullptr, L"hustler_game.dll",
                                                                 L"tequila_native.dll"};

struct ModuleHooks {
    HMODULE module = nullptr;
    Import create;
    Import read;
    Import close;
    std::atomic<CreateFn> o_create{nullptr};
    std::atomic<ReadFn> o_read{nullptr};
    std::atomic<CloseFn> o_close{nullptr};
    bool uses_ports = false;
    bool installed = false;
};

std::array<ModuleHooks, kModules> g_modules;
std::mutex g_install_mx;
std::atomic<bool> g_file_hooks{false};

struct OpenRanged {
    std::string key;
    bool overlapped = false;
};
std::shared_mutex g_handles_mx;
std::unordered_map<HANDLE, OpenRanged> g_handles;
std::atomic<std::size_t> g_handle_count{0u};

bool ranged_handle(HANDLE file, OpenRanged& out) noexcept {
    if (g_handle_count.load(std::memory_order_acquire) == 0u) {
        return false;
    }
    try {
        const std::shared_lock lock(g_handles_mx);
        const auto it = g_handles.find(file);
        if (it == g_handles.end()) {
            return false;
        }
        out = it->second;
        return true;
    } catch (...) {
        return false;
    }
}

std::string narrow(const wchar_t* path) {
    std::string out;
    if (path == nullptr) {
        return out;
    }
    const int n = WideCharToMultiByte(CP_UTF8, 0, path, -1, nullptr, 0, nullptr, nullptr);
    if (n > 1) {
        out.resize(static_cast<std::size_t>(n));
        WideCharToMultiByte(CP_UTF8, 0, path, -1, out.data(), n, nullptr, nullptr);
        out.pop_back();
    }
    return out;
}

void note_open(HANDLE file, const wchar_t* path, DWORD flags, bool uses_ports) noexcept {
    if (!g_have_ranges.load(std::memory_order_acquire)) {
        return;
    }
    try {
        const auto snap = snapshot();
        if (!snap || snap->empty()) {
            return;
        }
        const br::TitleFile* const tf = snap->match_open_path(path);
        if (tf == nullptr) {
            return;
        }
        LARGE_INTEGER size{};
        if (GetFileSizeEx(file, &size) == 0 || static_cast<std::uint64_t>(size.QuadPart) != tf->size) {
            log_once("size", tf->key,
                     "[vise-vfs] byte ranges: " + narrow(path) + " is not the size " + tf->rel +
                         " had when the ranges were loaded; its reads are not changed");
            return;
        }
        const bool overlapped = (flags & FILE_FLAG_OVERLAPPED) != 0u;
        if (overlapped && uses_ports) {
            log_once("port", tf->key,
                     "[vise-vfs] byte ranges: " + tf->rel +
                         " is opened for reads that may finish at a completion port, which is not supported; "
                         "its reads are not changed");
            return;
        }
        {
            const std::unique_lock lock(g_handles_mx);
            g_handles.insert_or_assign(file, OpenRanged{tf->key, overlapped});
            g_handle_count.store(g_handles.size(), std::memory_order_release);
        }
        log_once("open", tf->key, "[vise-vfs] byte ranges: serving " + tf->rel + " to " + narrow(path));
    } catch (...) {
        // Out of memory: this handle reads the stock file.
    }
}

// A stock read that has ended when this returns, on either kind of handle.
BOOL read_stock(ReadFn original, CloseFn close, bool overlapped, HANDLE file, LPVOID out, DWORD bytes, DWORD& got,
                LPOVERLAPPED place) noexcept {
    if (!overlapped) {
        return original(file, out, bytes, &got, place);
    }
    // With an event of its own: the caller's must not be set before the range bytes are in.
    OVERLAPPED mine{};
    mine.Offset = place->Offset;
    mine.OffsetHigh = place->OffsetHigh;
    mine.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    if (mine.hEvent == nullptr) {
        return FALSE;
    }
    BOOL ok = original(file, out, bytes, nullptr, &mine);
    if (ok || GetLastError() == ERROR_IO_PENDING) {
        ok = GetOverlappedResult(file, &mine, &got, TRUE);
    }
    const DWORD error = GetLastError();
    close(mine.hEvent);
    SetLastError(error);
    return ok;
}

void finish(LPOVERLAPPED place, DWORD got) noexcept {
    place->Internal = 0u;  // STATUS_SUCCESS
    place->InternalHigh = got;
    if (place->hEvent != nullptr) {
        SetEvent(place->hEvent);
    }
}

template <std::size_t M>
HANDLE WINAPI create_file(LPCWSTR path, DWORD access, DWORD share, LPSECURITY_ATTRIBUTES security, DWORD disposition,
                          DWORD flags, HANDLE like) noexcept {
    const Inside inside;
    ModuleHooks& m = g_modules[M];
    const HANDLE file = m.o_create.load(std::memory_order_acquire)(path, access, share, security, disposition, flags,
                                                                   like);
    const DWORD error = GetLastError();
    const bool reads_only = (access & (GENERIC_READ | FILE_READ_DATA)) != 0u &&
                            (access & (GENERIC_WRITE | FILE_WRITE_DATA | FILE_APPEND_DATA)) == 0u;
    if (file != INVALID_HANDLE_VALUE && path != nullptr && reads_only) {
        note_open(file, path, flags, m.uses_ports);
    }
    SetLastError(error);
    return file;
}

template <std::size_t M>
BOOL WINAPI close_handle(HANDLE object) noexcept {
    const Inside inside;
    if (g_handle_count.load(std::memory_order_acquire) != 0u) {
        try {
            // Before the handle is closed: another thread may get the same value at once.
            const std::unique_lock lock(g_handles_mx);
            g_handles.erase(object);
            g_handle_count.store(g_handles.size(), std::memory_order_release);
        } catch (...) {
        }
    }
    return g_modules[M].o_close.load(std::memory_order_acquire)(object);
}

template <std::size_t M>
BOOL WINAPI read_file(HANDLE file, LPVOID out, DWORD bytes, LPDWORD done, LPOVERLAPPED place) noexcept {
    const Inside inside;
    ModuleHooks& m = g_modules[M];
    const ReadFn original = m.o_read.load(std::memory_order_acquire);
    OpenRanged ranged;
    if (bytes == 0u || out == nullptr || !ranged_handle(file, ranged)) {
        return original(file, out, bytes, done, place);
    }
    std::shared_ptr<const br::Snapshot> snap;
    try {
        snap = snapshot();
    } catch (...) {
    }
    const br::TitleFile* const tf = snap ? snap->find_key(ranged.key) : nullptr;
    if (tf == nullptr || (ranged.overlapped && place == nullptr)) {
        return original(file, out, bytes, done, place);
    }
    std::uint64_t at = 0u;
    if (place != nullptr) {
        at = (static_cast<std::uint64_t>(place->OffsetHigh) << 32u) | place->Offset;
    } else {
        LARGE_INTEGER zero{};
        LARGE_INTEGER pos{};
        if (SetFilePointerEx(file, zero, &pos, FILE_CURRENT) == 0) {
            return original(file, out, bytes, done, place);
        }
        at = static_cast<std::uint64_t>(pos.QuadPart);
    }
    if (!tf->ranges.touches(at, bytes)) {
        return original(file, out, bytes, done, place);
    }
    if (done != nullptr) {
        *done = 0u;
    }
    if (ranged.overlapped && place->hEvent != nullptr) {
        // A reused manual-reset event can already be signaled. Clear it so a waiter
        // cannot run before the range bytes are in the buffer.
        ResetEvent(place->hEvent);
    }
    DWORD got = 0u;
    if (!read_stock(original, m.o_close.load(std::memory_order_acquire), ranged.overlapped, file, out, bytes, got,
                    place)) {
        return FALSE;
    }
    tf->ranges.splice(at, std::span(static_cast<std::uint8_t*>(out), static_cast<std::size_t>(got)));
    if (done != nullptr) {
        *done = got;
    }
    if (place != nullptr) {
        finish(place, got);
    }
    if (g_file_reads.fetch_add(1u, std::memory_order_relaxed) == 0u) {
        try {
            log_line("[vise-vfs] byte ranges: first read of " + tf->rel + " served (file read at " +
                     std::to_string(at) + ", " + std::to_string(got) + " bytes)");
        } catch (...) {
        }
    }
    return TRUE;
}

template <std::size_t M>
std::string install_module() {
    ModuleHooks& m = g_modules[M];
    if (m.installed || m.module == nullptr) {
        return {};
    }
    Import create;
    Import read;
    Import close;
    if (!find_import(m.module, "CreateFileW", create) || !find_import(m.module, "ReadFile", read) ||
        !find_import(m.module, "CloseHandle", close)) {
        return "the module does not import CreateFileW, ReadFile and CloseHandle, or another mod changed them";
    }
    Import port;
    m.uses_ports = find_import(m.module, "CreateIoCompletionPort", port);
    m.create = create;
    m.read = read;
    m.close = close;
    m.o_create.store(reinterpret_cast<CreateFn>(create.original), std::memory_order_release);
    m.o_read.store(reinterpret_cast<ReadFn>(read.original), std::memory_order_release);
    m.o_close.store(reinterpret_cast<CloseFn>(close.original), std::memory_order_release);
    // CreateFileW last: until it is in, the other two know no handle and only pass on.
    if (!replace(m.close, reinterpret_cast<void*>(&close_handle<M>)) ||
        !replace(m.read, reinterpret_cast<void*>(&read_file<M>)) ||
        !replace(m.create, reinterpret_cast<void*>(&create_file<M>))) {
        restore(m.read, reinterpret_cast<void*>(&read_file<M>));
        restore(m.close, reinterpret_cast<void*>(&close_handle<M>));
        return "the module's imports cannot be changed";
    }
    m.installed = true;
    return {};
}

template <std::size_t M>
void remove_module() noexcept {
    ModuleHooks& m = g_modules[M];
    if (!m.installed) {
        return;
    }
    restore(m.create, reinterpret_cast<void*>(&create_file<M>));
    restore(m.read, reinterpret_cast<void*>(&read_file<M>));
    restore(m.close, reinterpret_cast<void*>(&close_handle<M>));
    m.installed = false;
}

// ---- DirectStorage --------------------------------------------------------------------------
// Layout, import slot and vtable slots as vise-textures uses them on 1.0.2.1.

struct DsRequest {
    std::uint64_t options;
    void* destination;
    std::uint64_t page_offset;
    std::uint32_t destination_size;
    std::uint32_t pad0;
    const void* source;
    std::uint64_t offset;
    std::uint32_t source_size;
    std::uint32_t intermediate_size;
    std::uint64_t tag;
    const char* name;
};
static_assert(sizeof(DsRequest) == 0x48, "DirectStorage request layout");

struct DsQueueDesc {
    std::uint64_t source_type;
    std::uint16_t capacity;
    std::int8_t priority;
    const char* name;
    std::uint64_t unknown;
};

using GetFactoryFn = HRESULT (*)(const GUID*, void**);
using OpenFileFn = HRESULT (*)(void*, const wchar_t*, const GUID*, void**);
using CreateQueueFn = HRESULT (*)(void*, const DsQueueDesc*, const GUID*, void**);
using EnqueueFn = void (*)(void*, const DsRequest*);

constexpr std::uintptr_t kGetFactoryIatRva = 0x6793FB8;  // the title's import slot for DStorageGetFactory
constexpr GUID kFactoryIid = {0x62959D11, 0xD45F, 0x4884, {0xA0, 0xA3, 0xF7, 0x86, 0x2E, 0xA2, 0x43, 0xAE}};
constexpr int kOpenFileSlot = 4;
constexpr int kCreateQueueSlot = 10;
constexpr int kEnqueueSlot = 3;
constexpr std::uint64_t kZlibFlag = 1;
constexpr std::uint64_t kMemorySourceFlag = 1ull << 22;
constexpr std::size_t kMaxPathChars = 1024;
constexpr std::uint64_t kMaxServedBytes = 256ull << 20;

constexpr std::size_t kMaxQueueHooks = 8;
struct QueueHookEntry {
    void** vtable = nullptr;
    void** slot = nullptr;
    EnqueueFn original = nullptr;
};
std::array<QueueHookEntry, kMaxQueueHooks> g_queue_hooks{};
std::atomic<std::size_t> g_queue_hook_count{0};
std::mutex g_ds_mx;
std::atomic<OpenFileFn> g_open_file{nullptr};
std::atomic<CreateQueueFn> g_create_queue{nullptr};
void** g_open_file_slot = nullptr;
void** g_create_queue_slot = nullptr;
std::atomic<bool> g_ds_hooks{false};

// IDStorageFile objects of ranged files. An address the factory hands out again for
// another file is dropped at that open, so a stale entry cannot be read through.
std::shared_mutex g_ds_files_mx;
std::unordered_map<const void*, std::string> g_ds_files;
std::atomic<std::size_t> g_ds_file_count{0u};

// Answers handed to the queue: kept for the process lifetime, as the queue may read
// them after Enqueue returns. Keyed by (ranges generation, file, offset, size).
std::mutex g_served_mx;
std::map<std::tuple<std::uint64_t, std::string, std::uint64_t, std::uint32_t>, std::unique_ptr<std::vector<std::uint8_t>>>
    g_served;

bool seh_read_ptr(void** dst, void* const* src) noexcept {
    __try {
        *dst = *src;
        return *dst != nullptr;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_copy_request(DsRequest* dst, const DsRequest* src) noexcept {
    __try {
        *dst = *src;
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_copy_path(wchar_t* dst, std::size_t cap, const wchar_t* src) noexcept {
    __try {
        std::size_t n = 0;
        while (n + 1u < cap && src[n] != L'\0') {
            dst[n] = src[n];
            ++n;
        }
        dst[n] = L'\0';
        return n > 0u && src[n] == L'\0';
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

HRESULT seh_call_get_factory(GetFactoryFn fn, const GUID* iid, void** obj) noexcept {
    __try {
        return fn != nullptr ? fn(iid, obj) : E_FAIL;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return E_FAIL;
    }
}

HRESULT seh_call_open_file(OpenFileFn fn, void* factory, const wchar_t* path, const GUID* iid, void** obj) noexcept {
    __try {
        return fn != nullptr ? fn(factory, path, iid, obj) : E_FAIL;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return E_FAIL;
    }
}

HRESULT seh_call_create_queue(CreateQueueFn fn, void* factory, const DsQueueDesc* desc, const GUID* iid,
                              void** obj) noexcept {
    __try {
        return fn != nullptr ? fn(factory, desc, iid, obj) : E_FAIL;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return E_FAIL;
    }
}

void seh_call_enqueue(EnqueueFn fn, void* queue, const DsRequest* req) noexcept {
    __try {
        if (fn != nullptr) {
            fn(queue, req);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

EnqueueFn find_original_enqueue(void* queue) noexcept {
    const std::size_t count = g_queue_hook_count.load(std::memory_order_acquire);
    if (count == 0u) {
        return nullptr;
    }
    void* vtable = nullptr;
    if (queue != nullptr && seh_read_ptr(&vtable, static_cast<void* const*>(queue))) {
        for (std::size_t i = 0; i < count && i < kMaxQueueHooks; ++i) {
            if (g_queue_hooks[i].vtable == static_cast<void**>(vtable)) {
                return g_queue_hooks[i].original;
            }
        }
    }
    return g_queue_hooks[0].original;
}

void ds_enqueue(void* queue, const DsRequest* r) noexcept;

bool hook_queue_vtable_locked(void** qm) noexcept {
    if (!readable(qm, sizeof(void*) * (kEnqueueSlot + 1), false) || !readable(qm[kEnqueueSlot], 1, true)) {
        return false;
    }
    if (qm[kEnqueueSlot] == reinterpret_cast<void*>(&ds_enqueue)) {
        return true;
    }
    const std::size_t count = g_queue_hook_count.load(std::memory_order_relaxed);
    for (std::size_t i = 0; i < count && i < kMaxQueueHooks; ++i) {
        if (g_queue_hooks[i].vtable == qm) {
            return set_slot(&qm[kEnqueueSlot], reinterpret_cast<void*>(&ds_enqueue));
        }
    }
    if (count >= kMaxQueueHooks) {
        return false;
    }
    g_queue_hooks[count] = QueueHookEntry{qm, &qm[kEnqueueSlot], reinterpret_cast<EnqueueFn>(qm[kEnqueueSlot])};
    g_queue_hook_count.store(count + 1u, std::memory_order_release);
    if (!set_slot(&qm[kEnqueueSlot], reinterpret_cast<void*>(&ds_enqueue))) {
        g_queue_hook_count.store(count, std::memory_order_release);
        g_queue_hooks[count] = {};
        return false;
    }
    return true;
}

HRESULT ds_open_file(void* factory, const wchar_t* path, const GUID* iid, void** obj) noexcept {
    const Inside inside;
    const HRESULT hr = seh_call_open_file(g_open_file.load(std::memory_order_acquire), factory, path, iid, obj);
    void* opened = nullptr;
    if (FAILED(hr) || obj == nullptr || !seh_read_ptr(&opened, obj)) {
        return hr;
    }
    try {
        const br::TitleFile* tf = nullptr;
        std::shared_ptr<const br::Snapshot> snap;
        wchar_t copied[kMaxPathChars]{};
        if (g_have_ranges.load(std::memory_order_acquire) && path != nullptr &&
            seh_copy_path(copied, kMaxPathChars, path)) {
            snap = snapshot();
            tf = snap ? snap->match_open_path(copied) : nullptr;
        }
        if (tf != nullptr || g_ds_file_count.load(std::memory_order_acquire) != 0u) {
            const std::unique_lock lock(g_ds_files_mx);
            if (tf != nullptr) {
                g_ds_files.insert_or_assign(opened, tf->key);
            } else {
                g_ds_files.erase(opened);
            }
            g_ds_file_count.store(g_ds_files.size(), std::memory_order_release);
        }
        if (tf != nullptr) {
            log_once("ds-open", tf->key,
                     "[vise-vfs] byte ranges: serving " + tf->rel + " to DirectStorage reads of " + narrow(copied));
        }
    } catch (...) {
    }
    return hr;
}

HRESULT ds_create_queue(void* factory, const DsQueueDesc* desc, const GUID* iid, void** out_queue) noexcept {
    const Inside inside;
    const HRESULT hr = seh_call_create_queue(g_create_queue.load(std::memory_order_acquire), factory, desc, iid,
                                             out_queue);
    void* queue = nullptr;
    void* vtable = nullptr;
    if (SUCCEEDED(hr) && out_queue != nullptr && seh_read_ptr(&queue, out_queue) &&
        seh_read_ptr(&vtable, static_cast<void* const*>(queue))) {
        std::lock_guard lock(g_ds_mx);
        if (g_ds_hooks.load(std::memory_order_acquire)) {
            (void)hook_queue_vtable_locked(static_cast<void**>(vtable));
        }
    }
    return hr;
}

// The stock window with the ranges over it, kept for the process lifetime; nullptr
// when it cannot be read or the budget is spent.
const std::uint8_t* served_window(std::uint64_t generation, const br::TitleFile& tf, std::uint64_t at,
                                  std::uint32_t size) {
    const auto key = std::make_tuple(generation, tf.key, at, size);
    std::lock_guard lock(g_served_mx);
    if (const auto it = g_served.find(key); it != g_served.end()) {
        return it->second->data();
    }
    if (g_ds_bytes.load(std::memory_order_relaxed) + size > kMaxServedBytes) {
        log_once("budget", tf.key,
                 "[vise-vfs] byte ranges: 256 MiB of DirectStorage answers kept; further reads of " + tf.rel +
                     " are stock");
        return nullptr;
    }
    auto buffer = std::make_unique<std::vector<std::uint8_t>>(size);
    if (!read_stock_window(tf, at, *buffer)) {
        log_once("stock-read", tf.key, "[vise-vfs] byte ranges: could not read stock bytes of " + tf.rel +
                                           "; DirectStorage reads of it are stock");
        return nullptr;
    }
    tf.ranges.splice(at, *buffer);
    const std::uint8_t* const data = buffer->data();
    g_served.emplace(key, std::move(buffer));
    g_ds_bytes.fetch_add(size, std::memory_order_relaxed);
    return data;
}

void ds_enqueue(void* queue, const DsRequest* r) noexcept {
    const Inside inside;
    const EnqueueFn original = find_original_enqueue(queue);
    DsRequest req{};
    if (g_ds_file_count.load(std::memory_order_acquire) == 0u || !seh_copy_request(&req, r) ||
        req.source == nullptr || (req.options & kMemorySourceFlag) != 0u || req.source_size == 0u) {
        seh_call_enqueue(original, queue, r);
        return;
    }
    bool served = false;
    try {
        std::string key;
        {
            const std::shared_lock lock(g_ds_files_mx);
            if (const auto it = g_ds_files.find(req.source); it != g_ds_files.end()) {
                key = it->second;
            }
        }
        std::uint64_t generation = 0u;
        const auto snap = key.empty() ? nullptr : snapshot(&generation);
        const br::TitleFile* const tf = snap ? snap->find_key(key) : nullptr;
        if (tf != nullptr && tf->ranges.touches(req.offset, req.source_size)) {
            if ((req.options & kZlibFlag) != 0u || req.source_size != req.destination_size) {
                log_once("ds-compressed", tf->key,
                         "[vise-vfs] byte ranges: a compressed DirectStorage read of " + tf->rel +
                             " covers a range; compressed reads are not changed");
            } else if (const std::uint8_t* const bytes = served_window(generation, *tf, req.offset, req.source_size)) {
                DsRequest mine = req;
                mine.options = req.options | kMemorySourceFlag;
                mine.source = bytes;
                mine.offset = 0u;
                mine.intermediate_size = 0u;
                served = true;
                seh_call_enqueue(original, queue, &mine);
                if (g_ds_reads.fetch_add(1u, std::memory_order_relaxed) == 0u) {
                    log_line("[vise-vfs] byte ranges: first DirectStorage read of " + tf->rel + " served (offset " +
                             std::to_string(req.offset) + ", " + std::to_string(req.source_size) + " bytes)");
                }
            }
        }
    } catch (...) {
    }
    if (!served) {
        seh_call_enqueue(original, queue, r);
    }
}

std::string hook_factory_locked(void* factory) {
    if (!readable(factory, sizeof(void*), false)) {
        return "DirectStorage did not hand out its factory";
    }
    auto** const fm = *static_cast<void***>(factory);
    if (!readable(fm, sizeof(void*) * (kCreateQueueSlot + 1), false) || !readable(fm[kOpenFileSlot], 1, true) ||
        !readable(fm[kCreateQueueSlot], 1, true)) {
        return "DirectStorage's factory looks different";
    }
    auto* const orig_create_queue = fm[kCreateQueueSlot] == reinterpret_cast<void*>(&ds_create_queue)
                                        ? g_create_queue.load(std::memory_order_acquire)
                                        : reinterpret_cast<CreateQueueFn>(fm[kCreateQueueSlot]);
    auto* const orig_open_file = fm[kOpenFileSlot] == reinterpret_cast<void*>(&ds_open_file)
                                     ? g_open_file.load(std::memory_order_acquire)
                                     : reinterpret_cast<OpenFileFn>(fm[kOpenFileSlot]);
    const DsQueueDesc desc{0, 16, 0, "vise-vfs", 1};
    void* queue = nullptr;
    if (FAILED(seh_call_create_queue(orig_create_queue, factory, &desc, nullptr, &queue)) ||
        !readable(queue, sizeof(void*), false)) {
        return "DirectStorage did not make a queue";
    }
    if (!hook_queue_vtable_locked(*static_cast<void***>(queue))) {
        return "cannot change DirectStorage's queue method";
    }
    // CreateQueue and Enqueue before OpenFile, so no ranged file can enqueue unhooked.
    g_create_queue.store(orig_create_queue, std::memory_order_release);
    if (fm[kCreateQueueSlot] != reinterpret_cast<void*>(&ds_create_queue)) {
        if (!set_slot(&fm[kCreateQueueSlot], reinterpret_cast<void*>(&ds_create_queue))) {
            return "cannot change DirectStorage's queue-create method";
        }
        g_create_queue_slot = &fm[kCreateQueueSlot];
    }
    g_open_file.store(orig_open_file, std::memory_order_release);
    if (fm[kOpenFileSlot] != reinterpret_cast<void*>(&ds_open_file)) {
        if (!set_slot(&fm[kOpenFileSlot], reinterpret_cast<void*>(&ds_open_file))) {
            if (g_create_queue_slot != nullptr) {
                set_slot(g_create_queue_slot, reinterpret_cast<void*>(orig_create_queue));
                g_create_queue_slot = nullptr;
            }
            return "cannot change DirectStorage's file method";
        }
        g_open_file_slot = &fm[kOpenFileSlot];
    }
    g_ds_hooks.store(true, std::memory_order_release);
    return {};
}

void remove_ds_locked() noexcept {
    const std::size_t qcount = g_queue_hook_count.load(std::memory_order_acquire);
    for (std::size_t i = 0; i < qcount && i < kMaxQueueHooks; ++i) {
        if (g_queue_hooks[i].slot != nullptr && readable(g_queue_hooks[i].slot, sizeof(void*), false) &&
            *g_queue_hooks[i].slot == reinterpret_cast<void*>(&ds_enqueue)) {
            set_slot(g_queue_hooks[i].slot, reinterpret_cast<void*>(g_queue_hooks[i].original));
        }
    }
    // The entries stay: a call that loaded ds_enqueue before the restore still needs its original.
    if (g_open_file_slot != nullptr && *g_open_file_slot == reinterpret_cast<void*>(&ds_open_file)) {
        set_slot(g_open_file_slot, reinterpret_cast<void*>(g_open_file.load(std::memory_order_acquire)));
    }
    if (g_create_queue_slot != nullptr && *g_create_queue_slot == reinterpret_cast<void*>(&ds_create_queue)) {
        set_slot(g_create_queue_slot, reinterpret_cast<void*>(g_create_queue.load(std::memory_order_acquire)));
    }
    g_open_file_slot = nullptr;
    g_create_queue_slot = nullptr;
    g_ds_hooks.store(false, std::memory_order_release);
}

#endif  // VISE_RANGE_READS_WIN64

}  // namespace

void set_ranges(std::shared_ptr<const byte_ranges::Snapshot> snap) noexcept {
    const bool have = snap && !snap->empty();
    {
        std::lock_guard lock(g_snapshot_mx);
        g_snapshot = std::move(snap);
        g_generation.fetch_add(1u, std::memory_order_relaxed);
    }
    g_have_ranges.store(have, std::memory_order_release);
}

void set_log(LogFn log, void* user) noexcept {
    g_log_user.store(user, std::memory_order_release);
    g_log.store(log, std::memory_order_release);
}

std::string install_file_hooks(std::uintptr_t title_base) {
#if VISE_RANGE_READS_WIN64
    if (title_base == 0u) {
        return "no matched game image";
    }
    if (!pin_self()) {
        return "could not keep vise-vfs loaded";
    }
    std::lock_guard lock(g_install_mx);
    std::string result;
    const auto add = [&result](const wchar_t* name, const std::string& why) {
        if (!why.empty()) {
            result += (result.empty() ? "" : "; ") + (name == nullptr ? std::string("title image") : narrow(name)) +
                      ": " + why;
        }
    };
    g_modules[0].module = reinterpret_cast<HMODULE>(title_base);
    for (std::size_t i = 1u; i < kModules; ++i) {
        g_modules[i].module = GetModuleHandleW(kRunnerModules[i]);
    }
    add(kRunnerModules[0], install_module<0>());
    add(kRunnerModules[1], install_module<1>());
    add(kRunnerModules[2], install_module<2>());
    g_file_hooks.store(g_modules[0].installed || g_modules[1].installed || g_modules[2].installed,
                       std::memory_order_release);
    return result;
#else
    (void)title_base;
    return "Win64 only";
#endif
}

std::string install_ds_hooks(std::uintptr_t title_base) {
#if VISE_RANGE_READS_WIN64
    if (title_base == 0u) {
        return "no matched game image";
    }
    if (g_ds_hooks.load(std::memory_order_acquire)) {
        return {};
    }
    if (!pin_self()) {
        return "could not keep vise-vfs loaded";
    }
    void** const iat = reinterpret_cast<void**>(title_base + kGetFactoryIatRva);
    void* fn = nullptr;
    if (!readable(iat, sizeof(void*), false) || !seh_read_ptr(&fn, iat) || !readable(fn, 1, true)) {
        return "the game's DirectStorage import is not bound yet";
    }
    void* factory = nullptr;
    if (FAILED(seh_call_get_factory(reinterpret_cast<GetFactoryFn>(fn), &kFactoryIid, &factory)) ||
        factory == nullptr) {
        return "DirectStorage did not hand out its factory";
    }
    std::lock_guard lock(g_ds_mx);
    if (g_ds_hooks.load(std::memory_order_acquire)) {
        return {};
    }
    return hook_factory_locked(factory);
#else
    (void)title_base;
    return "Win64 only";
#endif
}

bool file_hooks_installed() noexcept {
#if VISE_RANGE_READS_WIN64
    return g_file_hooks.load(std::memory_order_acquire);
#else
    return false;
#endif
}

bool ds_hooks_installed() noexcept {
#if VISE_RANGE_READS_WIN64
    return g_ds_hooks.load(std::memory_order_acquire);
#else
    return false;
#endif
}

bool remove() noexcept {
    set_ranges(nullptr);
#if VISE_RANGE_READS_WIN64
    {
        std::lock_guard lock(g_install_mx);
        remove_module<0>();
        remove_module<1>();
        remove_module<2>();
        g_file_hooks.store(false, std::memory_order_release);
    }
    {
        std::lock_guard lock(g_ds_mx);
        remove_ds_locked();
    }
    const ULONGLONG since = GetTickCount64();
    while (g_inside.load(std::memory_order_acquire) > 0 && GetTickCount64() - since < 500u) {
        Sleep(1u);
    }
    {
        const std::unique_lock lock(g_handles_mx);
        g_handles.clear();
        g_handle_count.store(0u, std::memory_order_release);
    }
    {
        const std::unique_lock lock(g_ds_files_mx);
        g_ds_files.clear();
        g_ds_file_count.store(0u, std::memory_order_release);
    }
    return g_inside.load(std::memory_order_acquire) == 0;
#else
    return true;
#endif
}

Stats stats() noexcept {
    return Stats{g_file_reads.load(std::memory_order_relaxed), g_ds_reads.load(std::memory_order_relaxed),
                 g_ds_bytes.load(std::memory_order_relaxed)};
}

}  // namespace vise_vfs::range_reads
