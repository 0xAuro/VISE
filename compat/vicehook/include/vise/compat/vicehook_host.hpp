#pragma once

/*
 * RAII helper for VISE hosts (vise_core.dll and offline test hosts) to preload
 * and bind VISE's clean-room ViceHook.dll before loading plugins.
 */

#include <vise/compat/vicehook_bridge.h>
#include <vise/native_registry.hpp>
#include <vise/offline_core.hpp>
#include <vise/offline_module.hpp>

#include <filesystem>
#include <memory>
#include <vector>

namespace vise::compat {

class ViceHookHostAttachment {
public:
    explicit ViceHookHostAttachment(vise::offline::Core& core) noexcept : core_(core) {}

    ~ViceHookHostAttachment() noexcept
    {
        detach();
    }

    ViceHookHostAttachment(const ViceHookHostAttachment&) = delete;
    ViceHookHostAttachment& operator=(const ViceHookHostAttachment&) = delete;

    // Attempts to load ViceHook.dll from an explicit path and bind it to Core.
    bool attach_from_path(const std::filesystem::path& dll_path) noexcept
    {
        detach();
        if (dll_path.empty())
            return false;

        try {
            auto module = std::make_unique<OfflineModule>(dll_path, false);
            if (!module->loaded())
                return false;

            const auto init_fn =
                module->symbol<vise_compat_vicehook_init_fn>("vise_compat_vicehook_init");
            const auto shutdown_fn =
                module->symbol<vise_compat_vicehook_shutdown_fn>("vise_compat_vicehook_shutdown");
            if (!init_fn)
                return false;

            set_native_exists_fn_ = module->symbol<vise_compat_vicehook_set_native_exists_fn>(
                "vise_compat_vicehook_set_native_exists");
            get_stats_fn_ = module->symbol<vise_compat_vicehook_get_stats_fn>(
                "vise_compat_vicehook_get_stats");

            auto session = std::make_unique<vise::offline::Core::Plugin>(core_);
            if (set_native_exists_fn_)
                set_native_exists_fn_(&ViceHookHostAttachment::query_native_exists, &core_);

            if (session->start(init_fn, shutdown_fn) != VISE_OK) {
                if (set_native_exists_fn_)
                    set_native_exists_fn_(nullptr, nullptr);
                set_native_exists_fn_ = nullptr;
                get_stats_fn_ = nullptr;
                return false;
            }

            module_ = std::move(module);
            session_ = std::move(session);
            attached_path_ = dll_path;
            return true;
        } catch (...) {
            detach();
            return false;
        }
    }

    // Searches candidate directories in priority order for ViceHook.dll and
    // attaches the first valid one found.
    bool attach_from_search_dirs(const std::vector<std::filesystem::path>& dirs) noexcept
    {
        std::error_code ec;
        for (const auto& dir : dirs) {
            if (dir.empty())
                continue;
            const auto candidate = dir / "ViceHook.dll";
            ec.clear();
            if (std::filesystem::is_regular_file(candidate, ec) && !ec) {
                if (attach_from_path(candidate))
                    return true;
            }
        }
        return false;
    }

    void detach() noexcept
    {
        if (session_) {
            session_->stop();
            session_.reset();
        }
        if (set_native_exists_fn_) {
            set_native_exists_fn_(nullptr, nullptr);
            set_native_exists_fn_ = nullptr;
        }
        get_stats_fn_ = nullptr;
        module_.reset();
        attached_path_.clear();
    }

    bool attached() const noexcept { return session_ != nullptr && module_ != nullptr; }

    const std::filesystem::path& path() const noexcept { return attached_path_; }

    bool query_stats(vise_vh_compat_stats_v1& out) const noexcept
    {
        if (!get_stats_fn_)
            return false;
        out = {};
        out.size = sizeof(out);
        return get_stats_fn_(&out) != 0;
    }

private:
    static int VISE_CALL query_native_exists(void* ctx, uint64_t hash) noexcept
    {
        const auto* core = static_cast<const vise::offline::Core*>(ctx);
        if (!core)
            return 0;
        const auto* registry = core->native_registry();
        return (registry && registry->contains(hash)) ? 1 : 0;
    }

    vise::offline::Core& core_;
    std::unique_ptr<OfflineModule> module_;
    std::unique_ptr<vise::offline::Core::Plugin> session_;
    vise_compat_vicehook_set_native_exists_fn set_native_exists_fn_ = nullptr;
    vise_compat_vicehook_get_stats_fn get_stats_fn_ = nullptr;
    std::filesystem::path attached_path_;
};

} // namespace vise::compat
