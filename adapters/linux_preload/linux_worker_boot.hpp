#pragma once

#include <atomic>
#include <cstddef>
#include <string_view>

namespace vise::linux_preload {

// How the LD_PRELOAD constructor brings up the worker thread.
// Linux rejects unshare(CLONE_NEWUSER) with EINVAL once the process has
// more than one thread, so the constructor must not spawn the worker
// before the host has had a chance to unshare.
enum class PreloadBoot : unsigned char {
    Disabled = 0, // VISE_LINUX_DISABLE=1: stay dormant until an explicit API call
    Eager = 1,    // VISE_LINUX_EAGER_WORKER=1 or VISE_LINUX_EAGER_INIT=1
    Deferred = 2  // single-threaded until unshare() returns 0 or pthread_create
};

struct PreloadBootInput {
    bool disable = false;             // VISE_LINUX_DISABLE=1
    bool eager_init = false;          // VISE_LINUX_EAGER_INIT=1
    bool eager_worker = false;        // VISE_LINUX_EAGER_WORKER=1
    bool defer_worker = false;        // VISE_LINUX_DEFER_WORKER=1
    bool defer_unshare = false;       // VISE_LINUX_DEFER_UNSHARE=1
    bool process_is_pengvin = false;  // basename contains "pengvin"
};

// True only for the exact value "1", matching VISE_LINUX_DISABLE.
[[nodiscard]] constexpr bool env_flag_one(const char* value) noexcept
{
    return value != nullptr && value[0] == '1' && value[1] == '\0';
}

// Case-insensitive substring match. "pengvin-linux" and "PengVIn" both hit.
[[nodiscard]] constexpr bool name_has_pengvin(std::string_view name) noexcept
{
    constexpr char needle[] = {'p', 'e', 'n', 'g', 'v', 'i', 'n'};
    constexpr std::size_t needle_len = sizeof(needle);
    if (name.size() < needle_len)
        return false;
    for (std::size_t i = 0; i + needle_len <= name.size(); ++i) {
        bool match = true;
        for (std::size_t j = 0; j < needle_len; ++j) {
            char c = name[i + j];
            if (c >= 'A' && c <= 'Z')
                c = static_cast<char>(c - 'A' + 'a');
            if (c != needle[j]) {
                match = false;
                break;
            }
        }
        if (match)
            return true;
    }
    return false;
}

// Final path component. Slashes in a directory that happens to contain
// "pengvin" must not force deferral of an unrelated binary.
[[nodiscard]] constexpr std::string_view path_basename(std::string_view path) noexcept
{
    const auto slash = path.find_last_of("/\\");
    if (slash == std::string_view::npos)
        return path;
    return path.substr(slash + 1u);
}

[[nodiscard]] constexpr PreloadBoot decide_preload_boot(const PreloadBootInput& in) noexcept
{
    if (in.disable)
        return PreloadBoot::Disabled;
    // Opt back into the historical constructor spawn. This wins over PengVIn
    // detection and over VISE_LINUX_DEFER_* so a renamed or wrapped runner
    // can still force the old behavior.
    if (in.eager_init || in.eager_worker)
        return PreloadBoot::Eager;
    // Deferred by default, including PengVIn and the explicit defer switches.
    // A host that never calls unshare starts the worker on its first
    // pthread_create. VISE_LINUX_EAGER_* above is the single-threaded opt-out.
    if (in.process_is_pengvin || in.defer_worker || in.defer_unshare)
        return PreloadBoot::Deferred;
    return PreloadBoot::Deferred;
}

// The interposer calls the real unshare first. Only a successful call has
// finished the single-thread window, so a failed unshare (EPERM / EINVAL)
// must not spawn yet — a later pthread_create still can.
[[nodiscard]] constexpr bool unshare_triggers_deferred_worker(int rc) noexcept
{
    return rc == 0;
}

// Once-gate for the deferred worker. compare-exchange claims the start;
// the thread-local depth stops the worker's own pthread_create from
// re-entering bootstrap on the same thread (that deadlocks the lifecycle mutex).
class DeferredWorkerGate {
public:
    void arm() noexcept
    {
        pending_.store(true, std::memory_order_release);
    }

    void disarm() noexcept
    {
        pending_.store(false, std::memory_order_release);
    }

    [[nodiscard]] bool pending() const noexcept
    {
        return pending_.load(std::memory_order_acquire);
    }

    [[nodiscard]] bool in_bootstrap() const noexcept
    {
        return depth() != 0;
    }

    void enter_bootstrap() noexcept
    {
        ++depth();
    }

    void leave_bootstrap() noexcept
    {
        int& slot = depth();
        if (slot > 0)
            --slot;
    }

    // True exactly once, and never while this thread is already inside bootstrap.
    [[nodiscard]] bool try_claim() noexcept
    {
        if (depth() != 0)
            return false;
        bool expected = true;
        return pending_.compare_exchange_strong(
            expected, false, std::memory_order_acq_rel, std::memory_order_acquire);
    }

private:
    // One slot per thread, shared by every gate. The process has a single
    // preload runtime, and the worker must not recurse through it.
    static int& depth() noexcept
    {
        thread_local int value = 0;
        return value;
    }

    std::atomic<bool> pending_{false};
};

} // namespace vise::linux_preload
