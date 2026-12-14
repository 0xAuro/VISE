#include "compat_overlay.hpp"

#include <algorithm>
#include <cmath>
#include <system_error>

namespace vise::compat {
namespace {

std::filesystem::path utf8_to_path(std::string_view text)
{
    const auto* begin = reinterpret_cast<const char8_t*>(text.data());
    return std::filesystem::path(std::u8string_view(begin, text.size()));
}

int32_t clamp_align(int32_t align) noexcept
{
    if (align == VISE_TEXT_ALIGN_CENTER)
        return VISE_TEXT_ALIGN_CENTER;
    if (align == VISE_TEXT_ALIGN_RIGHT)
        return VISE_TEXT_ALIGN_RIGHT;
    return VISE_TEXT_ALIGN_LEFT;
}

} // namespace

void CompatOverlayState::unpack_rgba(uint32_t rgba, float& r, float& g, float& b, float& a) noexcept
{
    r = static_cast<float>((rgba >> 24u) & 0xFFu) / 255.0f;
    g = static_cast<float>((rgba >> 16u) & 0xFFu) / 255.0f;
    b = static_cast<float>((rgba >> 8u) & 0xFFu) / 255.0f;
    a = static_cast<float>(rgba & 0xFFu) / 255.0f;
}

void CompatOverlayState::begin_frame() noexcept
{
    std::scoped_lock lock(mutex_);
    pending_.clear();
}

void CompatOverlayState::commit_frame() noexcept
{
    std::scoped_lock lock(mutex_);
    published_ = pending_;
    pending_.clear();
}

void CompatOverlayState::clear_all() noexcept
{
    std::scoped_lock lock(mutex_);
    pending_.clear();
    published_.clear();
    notifications_.clear();
    textures_.clear();
}

void CompatOverlayState::add_rect(float x, float y, float w, float h, uint32_t rgba) noexcept
{
    if ((rgba & 0xFFu) == 0u)
        return;
    if (!std::isfinite(x) || !std::isfinite(y) || !std::isfinite(w) || !std::isfinite(h))
        return;
    if (w <= 0.0f || h <= 0.0f)
        return;

    std::scoped_lock lock(mutex_);
    if (pending_.size() >= max_draw_commands)
        return;
    try {
        DrawCommand cmd{};
        cmd.kind = CommandKind::rect;
        cmd.x = x;
        cmd.y = y;
        cmd.w = w;
        cmd.h = h;
        cmd.rgba = rgba;
        pending_.push_back(std::move(cmd));
    } catch (...) {
    }
}

void CompatOverlayState::add_text(std::string_view utf8, float x, float y, float size_fraction,
                                  uint32_t rgba, int32_t align) noexcept
{
    if (utf8.empty() || (rgba & 0xFFu) == 0u)
        return;
    if (!std::isfinite(x) || !std::isfinite(y) || !std::isfinite(size_fraction) ||
        size_fraction <= 0.0f) {
        return;
    }

    std::scoped_lock lock(mutex_);
    if (pending_.size() >= max_draw_commands)
        return;
    try {
        DrawCommand cmd{};
        cmd.kind = CommandKind::text;
        cmd.x = x;
        cmd.y = y;
        cmd.size_or_opacity = size_fraction;
        cmd.rgba = rgba;
        cmd.align = clamp_align(align);
        cmd.text.assign(utf8.data(), std::min<std::size_t>(utf8.size(), 1024u));
        pending_.push_back(std::move(cmd));
    } catch (...) {
    }
}

bool CompatOverlayState::add_image(uint32_t texture_id, float x, float y, float w, float h,
                                   uint32_t rgba) noexcept
{
    if (texture_id == 0u || (rgba & 0xFFu) == 0u)
        return false;
    if (!std::isfinite(x) || !std::isfinite(y) || !std::isfinite(w) || !std::isfinite(h) ||
        w <= 0.0f) {
        return false;
    }

    std::scoped_lock lock(mutex_);
    const auto it = std::find_if(textures_.begin(), textures_.end(),
                                 [texture_id](const TextureRecord& rec) { return rec.id == texture_id; });
    if (it == textures_.end())
        return false;
    if (pending_.size() >= max_draw_commands)
        return false;
    try {
        DrawCommand cmd{};
        cmd.kind = CommandKind::image;
        cmd.texture_id = texture_id;
        cmd.x = x;
        cmd.y = y;
        cmd.w = w;
        cmd.h = h > 0.0f ? h : 0.0f;
        cmd.rgba = rgba;
        pending_.push_back(std::move(cmd));
        return true;
    } catch (...) {
        return false;
    }
}

uint32_t CompatOverlayState::register_texture(void* owner_module,
                                              const std::filesystem::path& base_dir,
                                              std::string_view utf8_path) noexcept
{
    if (utf8_path.empty())
        return 0u;
    try {
        std::filesystem::path candidate = utf8_to_path(utf8_path);
        if (candidate.is_relative() && !base_dir.empty())
            candidate = base_dir / candidate;
        std::error_code ec;
        if (!std::filesystem::is_regular_file(candidate, ec) || ec)
            return 0u;

        std::filesystem::path normalized = std::filesystem::weakly_canonical(candidate, ec);
        if (ec || normalized.empty())
            normalized = candidate.lexically_normal();
        const std::u8string u8 = normalized.u8string();
        std::string utf8(reinterpret_cast<const char*>(u8.data()), u8.size());

        std::scoped_lock lock(mutex_);
        for (const auto& existing : textures_) {
            if (existing.owner_module == owner_module && existing.resolved_path == normalized)
                return existing.id;
        }
        if (textures_.size() >= max_textures)
            return 0u;
        const uint32_t id = next_texture_id_++;
        if (next_texture_id_ == 0u)
            next_texture_id_ = 1u;
        textures_.push_back(TextureRecord{
            id, owner_module, std::move(normalized), std::move(utf8), 0u, 0u});
        return id;
    } catch (...) {
        return 0u;
    }
}

void CompatOverlayState::unregister_module_textures(void* owner_module) noexcept
{
    std::scoped_lock lock(mutex_);
    std::erase_if(textures_, [owner_module](const TextureRecord& rec) {
        return rec.owner_module == owner_module;
    });
}

bool CompatOverlayState::has_texture(uint32_t texture_id) const noexcept
{
    if (texture_id == 0u)
        return false;
    std::scoped_lock lock(mutex_);
    return std::any_of(textures_.begin(), textures_.end(),
                       [texture_id](const TextureRecord& rec) { return rec.id == texture_id; });
}

void CompatOverlayState::push_notification(std::string_view utf8, int32_t duration_ms) noexcept
{
    if (utf8.empty())
        return;
    const int32_t effective_ms = duration_ms > 0 ? std::min<int32_t>(duration_ms, 60000) : 4500;
    const auto expiry = std::chrono::steady_clock::now() + std::chrono::milliseconds(effective_ms);

    std::scoped_lock lock(mutex_);
    try {
        if (notifications_.size() >= max_notifications)
            notifications_.erase(notifications_.begin());
        notifications_.push_back(Notification{
            std::string(utf8.data(), std::min<std::size_t>(utf8.size(), 512u)),
            expiry,
        });
    } catch (...) {
    }
}

void CompatOverlayState::render(const vise_draw_api_v1* draw,
                                DrawImageFn draw_image_cb,
                                void* draw_image_ctx) const noexcept
{
    if (!draw || draw->size < sizeof(vise_draw_api_v1))
        return;
    const float vw = draw->viewport_width > 0.0f ? draw->viewport_width : 1920.0f;
    const float vh = draw->viewport_height > 0.0f ? draw->viewport_height : 1080.0f;

    std::vector<DrawCommand> commands;
    std::vector<std::string> active_toasts;
    const auto now = std::chrono::steady_clock::now();
    {
        std::scoped_lock lock(mutex_);
        commands = published_.empty() ? pending_ : published_;
        if (draw_image_cb) {
            for (auto& cmd : commands) {
                if (cmd.kind != CommandKind::image)
                    continue;
                const auto it = std::find_if(textures_.begin(), textures_.end(),
                                             [id = cmd.texture_id](const TextureRecord& rec) {
                                                 return rec.id == id;
                                             });
                if (it != textures_.end())
                    cmd.text = it->resolved_utf8;
            }
        }
        for (const auto& note : notifications_) {
            if (note.expires_at > now)
                active_toasts.push_back(note.text);
        }
    }

    for (const auto& cmd : commands) {
        float r = 0.0f, g = 0.0f, b = 0.0f, a = 0.0f;
        unpack_rgba(cmd.rgba, r, g, b, a);
        if (a <= 0.0f)
            continue;

        if (cmd.kind == CommandKind::rect && draw->draw_rect) {
            draw->draw_rect(draw->ctx, cmd.x * vw, cmd.y * vh, cmd.w * vw, cmd.h * vh,
                            r, g, b, a, 0.0f);
        } else if (cmd.kind == CommandKind::text && draw->draw_text) {
            // VISE draw_text uses font_scale relative to ~16px base font.
            const float font_scale = std::max(0.25f, (cmd.size_or_opacity * vh) / 16.0f);
            const vise_str_view_t view{cmd.text.data(), cmd.text.size()};
            draw->draw_text(draw->ctx, cmd.x * vw, cmd.y * vh, view, font_scale,
                            r, g, b, a, cmd.align);
        } else if (cmd.kind == CommandKind::image) {
            if (draw_image_cb) {
                if (!cmd.text.empty()) {
                    const vise_str_view_t path_view{cmd.text.data(), cmd.text.size()};
                    const float draw_h = cmd.h > 0.0f ? cmd.h * vh : 0.0f;
                    (void)draw_image_cb(draw_image_ctx, path_view,
                                        cmd.x * vw, cmd.y * vh, cmd.w * vw, draw_h,
                                        r, g, b, a);
                }
            } else if (draw->draw_rect_outline) {
                // Offline fallback when no GPU image callback is attached.
                const float fallback_h = (cmd.h > 0.0f ? cmd.h : cmd.w) * vh;
                draw->draw_rect_outline(draw->ctx, cmd.x * vw, cmd.y * vh, cmd.w * vw, fallback_h,
                                        r, g, b, a, 0.0f, 1.0f);
            }
        }
    }

    if (!active_toasts.empty() && draw->draw_rect && draw->draw_text) {
        const float box_w = std::min(420.0f, vw * 0.30f);
        const float box_h = 34.0f;
        const float pad = 12.0f;
        float cursor_y = 20.0f;
        const float box_x = std::max(12.0f, vw - box_w - 20.0f);
        for (const auto& text : active_toasts) {
            draw->draw_rect(draw->ctx, box_x, cursor_y, box_w, box_h, 0.06f, 0.07f, 0.10f, 0.86f, 4.0f);
            const vise_str_view_t view{text.data(), text.size()};
            draw->draw_text(draw->ctx, box_x + pad, cursor_y + 8.0f, view, 1.0f,
                            0.96f, 0.96f, 0.98f, 1.0f, VISE_TEXT_ALIGN_LEFT);
            cursor_y += box_h + 8.0f;
        }
    }
}

CompatOverlayState::Stats CompatOverlayState::stats() const noexcept
{
    std::scoped_lock lock(mutex_);
    const auto now = std::chrono::steady_clock::now();
    std::size_t live_notes = 0u;
    for (const auto& note : notifications_) {
        if (note.expires_at > now)
            ++live_notes;
    }
    return Stats{
        pending_.size(),
        published_.size(),
        live_notes,
        textures_.size(),
    };
}

std::vector<CompatOverlayState::DrawCommand> CompatOverlayState::snapshot_commands() const
{
    std::scoped_lock lock(mutex_);
    return published_.empty() ? pending_ : published_;
}

} // namespace vise::compat
