#include <vise/offline_core.hpp>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <utility>

#ifndef VISE_RELEASE_VERSION_STR
#define VISE_RELEASE_VERSION_STR "0.9.8"
#endif

namespace vise::offline {
namespace {
using Input = Core::PauseInput;
constexpr std::size_t visible_rows = 11;

struct Rect {
    float x, y, w, h;
    bool contains(const Input& in) const noexcept
    {
        return in.x >= x && in.x < x + w && in.y >= y && in.y < y + h;
    }
};

// Matches GTA VI's native GAME left sidebar (Save Game / Load Game / New Game):
// left-anchored #20202C column (516 / 1024 * h wide), leaving the blurred live
// game visible across the entire right portion of the viewport.
struct Layout {
    float scale;
    float sidebar_w;
    float header_x, header_y;
    float top_div_y, footer_div_y, footer_y;
    float row_h, pill_h;
    Rect list;

    Layout(float w, float h) noexcept
    {
        scale = h / 1024.f;
        sidebar_w = std::min(w, 516.f * scale);
        const float margin_x = std::min(31.f * scale, sidebar_w * 0.1f);
        const float content_w = std::max(0.f, sidebar_w - 2.f * margin_x);
        header_x = margin_x + 2.f * scale;
        header_y = 41.f * scale;
        top_div_y = 205.f * scale;
        row_h = 60.5f * scale;
        pill_h = 59.f * scale;
        list = {margin_x, 206.f * scale, content_w, row_h * static_cast<float>(visible_rows)};
        footer_div_y = 941.f * scale;
        footer_y = 958.f * scale;
    }
};

struct PageView {
    struct Label {
        std::array<char, Core::max_pause_label> bytes;
        std::size_t size;
    };
    std::array<Label, visible_rows> labels{};
    std::size_t first = 0, selected = 0, count = 0;
    bool gamepad = false;
};

void backdrop(const vise_draw_api_v1& d, const Layout& layout) noexcept
{
    // Opaque only across the left sidebar column so the underlying native main
    // pause sidebar cannot bleed through, while keeping the right blurred game
    // completely unobstructed (just like the native GAME sub-sidebar).
    d.draw_rect_gradient(d.ctx, 0.f, 0.f, layout.sidebar_w, d.viewport_height,
                         32.f / 255.f, 32.f / 255.f, 44.f / 255.f, 1.f,
                         32.f / 255.f, 32.f / 255.f, 44.f / 255.f, 1.f,
                         VISE_GRADIENT_VERTICAL);
}

void draw_divider(const vise_draw_api_v1& d, float x, float y, float w, float s,
                  float alpha) noexcept
{
    d.draw_rect_gradient(d.ctx, x, y, w, std::max(1.f, 1.5f * s),
                         1.f, 1.f, 1.f, 0.28f * alpha,
                         1.f, 1.f, 1.f, 0.08f * alpha,
                         VISE_GRADIENT_HORIZONTAL);
}

void paint(const vise_draw_api_v1& d, const Layout& layout, const PageView& page,
           float alpha) noexcept
{
    backdrop(d, layout);
    const float s = layout.scale;
    const auto& list = layout.list;
    const auto text = [&](float x, float y, std::string_view str, float size_px, int weight,
                          float r, float g, float b, float a, int align = VISE_TEXT_ALIGN_LEFT) {
        const vise_str_view_t label{str.data(), str.size()};
        d.draw_text_px(d.ctx, x, y, label, std::max(1.f, std::round(size_px)), weight,
                       r, g, b, a, align);
    };

    // Bold uppercase condensed header matching "GAME".
    text(layout.header_x, layout.header_y, "VISE PLUGINS", 42.f * s, VISE_TEXT_WEIGHT_BOLD,
         0.95f, 0.95f, 0.97f, alpha);
    draw_divider(d, list.x, layout.top_div_y, list.w, s, alpha);

    const float font_px = std::max(1.f, std::round(24.f * s));
    const float text_offset_y = (layout.pill_h - font_px) * 0.44f;
    const float text_offset_x = 17.f * s;
    const auto shown = std::min(visible_rows, page.count - page.first);
    for (std::size_t i = 0; i < shown; ++i) {
        const bool selected = page.first + i == page.selected;
        const float y = list.y + static_cast<float>(i) * layout.row_h;
        if (selected) {
            // GTA VI horizontal white-to-grey gradient highlight pill:
            // solid bright white on the left 45%, fading cleanly to cool grey on the right.
            const float split = list.w * 0.45f;
            const float pill_w = list.w;
            const float ph = layout.pill_h;
            const float hi = 249.f / 255.f;
            d.draw_rect(d.ctx, list.x, y, split, ph, hi, hi, hi, alpha, 0.f);
            d.draw_rect_gradient(d.ctx, list.x + split, y, pill_w - split, ph,
                                 hi, hi, hi, alpha,
                                 99.f / 255.f, 99.f / 255.f, 107.f / 255.f, alpha,
                                 VISE_GRADIENT_HORIZONTAL);
            // Crisp 1px right-side edge sheen matching native Load Game highlight.
            const float border = std::max(1.f, 1.f * s);
            d.draw_rect(d.ctx, list.x + pill_w - border, y, border, ph,
                        1.f, 1.f, 1.f, 0.28f * alpha, 0.f);
            d.draw_rect_gradient(d.ctx, list.x + split, y, pill_w - split, border,
                                 1.f, 1.f, 1.f, 0.f, 1.f, 1.f, 1.f, 0.22f * alpha,
                                 VISE_GRADIENT_HORIZONTAL);
            d.draw_rect_gradient(d.ctx, list.x + split, y + ph - border, pill_w - split, border,
                                 1.f, 1.f, 1.f, 0.f, 1.f, 1.f, 1.f, 0.22f * alpha,
                                 VISE_GRADIENT_HORIZONTAL);
        }

        const auto& label = page.labels[i];
        if (d.push_clip_rect && d.pop_clip_rect)
            d.push_clip_rect(d.ctx, list.x, y, std::max(0.f, list.w - 20.f * s), layout.pill_h);
        if (selected) {
            text(list.x + text_offset_x, y + text_offset_y, {label.bytes.data(), label.size},
                 font_px, VISE_TEXT_WEIGHT_SEMIBOLD,
                 20.f / 255.f, 20.f / 255.f, 24.f / 255.f, alpha);
        } else {
            text(list.x + text_offset_x, y + text_offset_y, {label.bytes.data(), label.size},
                 font_px, VISE_TEXT_WEIGHT_REGULAR,
                 236.f / 255.f, 236.f / 255.f, 242.f / 255.f, alpha);
        }
        if (d.push_clip_rect && d.pop_clip_rect)
            d.pop_clip_rect(d.ctx);
    }

    draw_divider(d, list.x, list.y + static_cast<float>(shown) * layout.row_h + 1.f * s,
                 list.w, s, alpha);

    if (page.count > visible_rows) {
        const float step = list.h / static_cast<float>(page.count);
        const float bar_x = list.x + list.w + 8.f * s;
        const float bar_w = std::max(2.f, 3.f * s);
        d.draw_rect(d.ctx, bar_x, list.y, bar_w, list.h, 1.f, 1.f, 1.f, 0.14f * alpha, 0.f);
        d.draw_rect(d.ctx, bar_x, list.y + static_cast<float>(page.first) * step, bar_w,
                    static_cast<float>(visible_rows) * step, 0.92f, 0.92f, 0.95f, 0.78f * alpha,
                    0.f);
    }

    // Bottom footer matching "Build 930.048.020" in the native GAME sidebar.
    draw_divider(d, list.x, layout.footer_div_y, list.w, s, alpha);
    const float footer_px = std::max(1.f, std::round(22.f * s));
    text(layout.header_x, layout.footer_y, "VISE " VISE_RELEASE_VERSION_STR, footer_px,
         VISE_TEXT_WEIGHT_REGULAR, 210.f / 255.f, 210.f / 255.f, 218.f / 255.f, alpha);

    char count[32]{};
    std::snprintf(count, sizeof(count), "%zu / %zu", page.selected + 1, page.count);
    text(list.x + list.w, layout.footer_y, count, footer_px, VISE_TEXT_WEIGHT_REGULAR,
         170.f / 255.f, 170.f / 255.f, 182.f / 255.f, alpha, VISE_TEXT_ALIGN_RIGHT);
}
} // namespace

bool Core::capture_pause_input(uint32_t vk, bool pressed, int wheel_delta) noexcept
{
    if (!plugins_open_)
        return false;
    uint32_t button = 0;
    switch (vk) {
    case 0: break; // wheel
    case 0x26: case 'W': button = Input::up; break;
    case 0x28: case 'S': button = Input::down; break;
    case 0x0D: case 0x20: button = Input::accept; break;
    case 0x01: button = Input::click; break;
    case 0x02: case 0x08: case 0x1B: button = Input::back; break;
    case 0x25: case 0x27: case 'A': case 'D': return true;
    default: return false;
    }
    std::scoped_lock lock(pause_mutex_);
    if (!plugins_open_)
        return false;
    if (pressed)
        plugins_.pending |= button;
    plugins_.wheel += wheel_delta;
    return true;
}

void Core::render_pause_plugins_backdrop(const vise_draw_api_v1& draw) noexcept
{
    {
        std::scoped_lock lock(pause_mutex_);
        if (!plugins_child_active_.load(std::memory_order_relaxed))
            return;
        if (pause_backend_.is_pause_open && !pause_backend_.is_pause_open(pause_backend_.user))
            return;
    }
    if (!draw.draw_rect_gradient || draw.viewport_width <= 0 || draw.viewport_height <= 0)
        return;
    const Layout layout(draw.viewport_width, draw.viewport_height);
    backdrop(draw, layout);
}

void Core::render_pause_plugins(const vise_draw_api_v1& draw, PauseInput input,
                                uint64_t now) noexcept
{
    PageView page{};
    std::unique_lock lock(pause_mutex_);
    if (!plugins_open_)
        return;
    const auto& backend = pause_backend_;
    const auto close = [&](bool focus) {
        if (backend.set_page_active &&
            backend.set_page_active(backend.user, plugins_row_, false, focus) != VISE_OK)
            return false;
        plugins_open_ = false;
        return true;
    };
    if (backend.is_pause_open && !backend.is_pause_open(backend.user)) {
        (void)close(false);
        plugins_open_ = false;
        return;
    }
    if (!draw.draw_rect || !draw.draw_rect_gradient || !draw.draw_text_px ||
        draw.viewport_width <= 0 || draw.viewport_height <= 0) {
        close(true);
        return;
    }
    auto& state = plugins_;
    std::array<const PauseSlot*, pause_capacity> items{};
    const auto* selected = find_pause_locked(state.selection);
    for (const auto& slot : pause_slots_) {
        if (slot.backend_row_id != plugins_row_ || !slot.owner ||
            slot.owner->state_.load() != Plugin::State::running)
            continue;
        if (&slot == selected)
            page.selected = page.count;
        items[page.count++] = &slot;
    }
    if (!page.count) {
        close(true);
        return;
    }

    const auto held = input.held | input.pad;
    if (!state.started) {
        state.started = true;
        state.opened_at = now;
        state.previous = held; // The opening Accept or returning Back may still be held.
        state.x = input.x;
        state.y = input.y;
        if (held)
            state.gamepad = input.pad != 0;
    }
    const auto pressed = (held | std::exchange(state.pending, 0u)) & ~state.previous;
    state.previous = held;
    const bool moved = input.x != state.x || input.y != state.y;
    state.x = input.x;
    state.y = input.y;
    const float enter_ms = state.from_child ? 90.f : 140.f;
    const float enter = std::clamp(static_cast<float>(now - state.opened_at) / enter_ms, 0.f, 1.f);
    float ease = 1.f - (1.f - enter) * (1.f - enter) * (1.f - enter);
    if (state.closing) {
        // Keep consuming the original press until release, even during a long hold.
        if (held & (Input::back | Input::click))
            state.closing_at = now;
        const float t = std::min(1.f, static_cast<float>(now - state.closing_at) / 120.f);
        if (t >= 1.f) {
            if (close(true))
                return;
            state.closing = false;
        } else {
            ease *= 1.f - t * t * (3.f - 2.f * t);
        }
    }
    const Layout layout(draw.viewport_width, draw.viewport_height);
    const auto keep_visible = [&] {
        const auto end = std::max(page.count, visible_rows) - visible_rows;
        state.first = std::min({state.first, page.selected, end});
        if (page.selected >= state.first + visible_rows)
            state.first = page.selected + 1 - visible_rows;
    };
    keep_visible();
    if (!state.closing) {
        if (pressed || moved || state.wheel)
            state.gamepad = (pressed & input.pad) != 0;
        const auto direction = held & (Input::up | Input::down);
        uint32_t move = pressed & (Input::up | Input::down);
        if (direction != state.repeat) {
            state.repeat = direction;
            state.repeat_at = now + 320;
        } else if (direction && now >= state.repeat_at) {
            move = direction;
            state.repeat_at = now + 90;
        }
        const int wheel = state.wheel / 120;
        state.wheel %= 120;
        bool accept = (pressed & Input::accept) != 0;
        const bool click = (pressed & Input::click) != 0;
        const auto shown = std::min(visible_rows, page.count - state.first);
        const Rect active_list{layout.list.x, layout.list.y, layout.list.w,
                               static_cast<float>(shown) * layout.row_h};
        if (wheel) {
            const int index = std::clamp(static_cast<int>(page.selected) - wheel,
                                         0, static_cast<int>(page.count) - 1);
            page.selected = static_cast<std::size_t>(index);
        } else if (move == Input::up) {
            page.selected = (page.selected + page.count - 1) % page.count;
        } else if (move == Input::down) {
            page.selected = (page.selected + 1) % page.count;
        } else if ((moved || click) && active_list.contains(input)) {
            const auto index = state.first + static_cast<std::size_t>(
                (input.y - layout.list.y) / layout.row_h);
            if (index < page.count) {
                page.selected = index;
                accept = click;
            }
        }
        keep_visible();
        const auto& chosen = *items[page.selected];
        state.selection = pause_handle_for_slot(chosen);
        const bool click_outside = click && input.x > layout.sidebar_w;
        if ((pressed & Input::back) || click_outside) {
            state.closing = true;
            state.closing_at = now;
        } else if (accept) {
            // Release native ownership before the plugin activates its own page.
            const auto handle = state.selection;
            if (!close(false))
                return;
            lock.unlock();
            // Plugin HUD callbacks have already run for this frame. Mask only
            // the left sidebar until the selected page gets its first HUD draw.
            backdrop(draw, layout);
            (void)dispatch_pause_select(handle);
            return;
        }
    }
    page.first = state.first;
    page.gamepad = state.gamepad;
    for (std::size_t i = 0; i < visible_rows && page.first + i < page.count; ++i) {
        const auto& slot = *items[page.first + i];
        page.labels[i] = {slot.label, slot.label_len};
    }
    lock.unlock();
    paint(draw, layout, page, ease);
}
} // namespace vise::offline
