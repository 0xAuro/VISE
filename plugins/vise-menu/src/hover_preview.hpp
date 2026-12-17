#pragma once

#include "hover_preview_target.hpp"
#include "scarlett_runtime.hpp"

#include <cstdint>
#include <vector>

namespace vise_menu {

[[nodiscard]] bool gameplay_ped_ready(const natives::Invoker& inv, vise::NativeHandle ped) noexcept;
[[nodiscard]] uint32_t capture_ped_appearance(const natives::Invoker& inv, vise::NativeHandle ped) noexcept;
[[nodiscard]] bool apply_ped_appearance(const natives::Invoker& inv, vise::NativeHandle ped,
                                       uint32_t collection) noexcept;

class HoverPreview {
public:
    struct EntityTasks {
        bool (*submit)(const natives::Invoker&, HoverPreviewTarget, vise::Vec3, float,
                       scarlett::AsyncEntityTask&, bool& transient_retry) noexcept;
        int (*poll)(scarlett::AsyncEntityTask&, vise::NativeHandle&, bool&) noexcept;
    };

    HoverPreview() noexcept;
    explicit HoverPreview(EntityTasks tasks) noexcept : tasks_(tasks) {}

    void select(const natives::Invoker& inv, HoverPreviewSelection selection);
    void tick(const natives::Invoker& inv, vise::NativeHandle ped, double dt, bool blocked);
    void activate(const natives::Invoker& inv, HoverPreviewKind kind, vise::NativeHandle ped = {},
                  HoverPreviewTarget commit = {});
    void shutdown(const natives::Invoker& inv);

private:
    enum class Phase { Debounce, LoadingModel, Submitting, Creating, Visible, Finished };

    static constexpr uint32_t kNoCollection = 0xFFFFu;
    // GTA VI cancels FORCE_APPLY_* when RELEASE_OUTFIT_COLLECTION runs on the same tick.
    static constexpr double kOutfitCollectionReleaseDelay = 2.0;
    static constexpr std::size_t kMaxDeferredOutfitCollections = 8u;

    struct DeferredOutfitCollection {
        uint32_t handle = kNoCollection;
        double remaining_seconds = 0.0;
    };

    void release_model(const natives::Invoker& inv);
    void delete_entity(const natives::Invoker& inv, HoverPreviewKind kind, vise::NativeHandle entity);
    void clear_entity(const natives::Invoker& inv);
    bool restore_appearance(const natives::Invoker& inv);
    void release_appearance(const natives::Invoker& inv);
    void defer_collection_release(const natives::Invoker& inv, uint32_t handle);
    void poll_deferred_collections(const natives::Invoker& inv, double dt);
    void flush_deferred_collections(const natives::Invoker& inv);
    void preview_appearance(const natives::Invoker& inv, vise::NativeHandle ped);
    void poll_entity(const natives::Invoker& inv);

    EntityTasks tasks_;
    HoverPreviewSelection selection_{};
    Phase phase_ = Phase::Debounce;
    bool debounce_started_ = false;
    bool activated_ = false;
    double elapsed_ = 0.0;
    uint64_t requested_model_ = 0u;
    scarlett::AsyncEntityTask task_{};
    HoverPreviewKind task_kind_ = HoverPreviewKind::None;
    vise::NativeHandle entity_{};
    vise::NativeHandle owner_{};
    float heading_ = 0.0f;
    uint32_t appearance_ = kNoCollection;
    bool appearance_changed_ = false;
    bool release_appearance_after_restore_ = false;
    std::vector<DeferredOutfitCollection> deferred_collections_{};
};

} // namespace vise_menu
