#pragma once

#include <vise.h>

#include <chrono>
#include <cstdint>
#include <filesystem>
#include <mutex>
#include <string>
#include <string_view>
#include <vector>

namespace vise::compat {

// Thread-safe immediate-mode 2D draw list and corner notification stack shared
// by the ViceHook and ScriptHook-VI compatibility layers.
//
// Script fibers append normalized (0..1) commands during a tick; begin_frame()
// publishes the previous frame's commands to the render snapshot and clears the
// pending buffer. render() replays the published snapshot plus active toasts
// through VISE's ABI 1.4 vise_draw_api_v1 callback.
class CompatOverlayState {
public:
    static constexpr std::size_t max_draw_commands = 8192u;
    static constexpr std::size_t max_notifications = 5u;
    static constexpr std::size_t max_textures = 1024u;

    using DrawImageFn = int (VISE_CALL *)(void* ctx, vise_str_view_t utf8_path,
                                          float x, float y, float w, float h,
                                          float r, float g, float b, float a);

    enum class CommandKind : uint8_t {
        rect = 0,
        text = 1,
        image = 2,
    };

    struct DrawCommand {
        CommandKind kind = CommandKind::rect;
        float x = 0.0f;
        float y = 0.0f;
        float w = 0.0f;
        float h = 0.0f;
        float size_or_opacity = 0.0f;
        uint32_t rgba = 0u;
        int32_t align = VISE_TEXT_ALIGN_LEFT;
        uint32_t texture_id = 0u;
        std::string text;
    };

    struct Notification {
        std::string text;
        std::chrono::steady_clock::time_point expires_at{};
    };

    struct TextureRecord {
        uint32_t id = 0u;
        void* owner_module = nullptr;
        std::filesystem::path resolved_path;
        std::string resolved_utf8;
        uint32_t width = 0u;
        uint32_t height = 0u;
    };

    struct Stats {
        std::size_t pending_commands = 0u;
        std::size_t published_commands = 0u;
        std::size_t active_notifications = 0u;
        std::size_t loaded_textures = 0u;
    };

    void begin_frame() noexcept;
    void commit_frame() noexcept;
    void clear_all() noexcept;

    void add_rect(float x, float y, float w, float h, uint32_t rgba) noexcept;
    void add_text(std::string_view utf8, float x, float y, float size_fraction,
                  uint32_t rgba, int32_t align) noexcept;
    bool add_image(uint32_t texture_id, float x, float y, float w, float h,
                   uint32_t rgba) noexcept;

    // Registers a texture path (if the file exists and is a regular file).
    // Returns 0 on failure, or a 1-based texture id on success.
    uint32_t register_texture(void* owner_module,
                              const std::filesystem::path& base_dir,
                              std::string_view utf8_path) noexcept;
    void unregister_module_textures(void* owner_module) noexcept;
    bool has_texture(uint32_t texture_id) const noexcept;

    void push_notification(std::string_view utf8, int32_t duration_ms = 4500) noexcept;

    void render(const vise_draw_api_v1* draw,
                DrawImageFn draw_image_cb = nullptr,
                void* draw_image_ctx = nullptr) const noexcept;

    Stats stats() const noexcept;
    std::vector<DrawCommand> snapshot_commands() const;

private:
    static void unpack_rgba(uint32_t rgba, float& r, float& g, float& b, float& a) noexcept;

    mutable std::mutex mutex_;
    std::vector<DrawCommand> pending_;
    std::vector<DrawCommand> published_;
    std::vector<Notification> notifications_;
    std::vector<TextureRecord> textures_;
    uint32_t next_texture_id_ = 1u;
};

} // namespace vise::compat
