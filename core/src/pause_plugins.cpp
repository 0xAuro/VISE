#include <vise/offline_core.hpp>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <utility>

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

// Save/load's safe-zone grid uses a 1920-wide column and a 200 + 92 header
// on a 3840 x 2160 canvas. Keep the background independent of that grid.
struct Layout {
    float scale;
    float left, top;
    Rect list, select, back;

    Layout(float w, float h, float ease) noexcept
    {
        const float unit = std::min(w / 3840.f, h / 2160.f);
        scale = unit * (0.985f + 0.015f * ease);
        left = w * .05f + 64 * unit;
        top = h * .05f + (56 + 32 * (1 - ease)) * unit;
        list = {left, top + 292 * scale, 1920 * scale, 128 * visible_rows * scale};
        const float right = w * .95f - 64 * unit;
        back = {right - 280 * unit, h * .95f - 84 * unit, 280 * unit, 84 * unit};
        select = {back.x - 396 * unit, back.y, 348 * unit, back.h};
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

void backdrop(const vise_draw_api_v1& d, float alpha) noexcept
{
    // Opaque even during transitions: the native sidebar and Photo Studio
    // legend still exist beneath the foreground draw list.
    d.draw_rect_gradient(d.ctx, 0, 0, d.viewport_width, d.viewport_height,
                         24/255.f, 24/255.f, 34/255.f, 1, 20/255.f, 20/255.f, 28/255.f, 1,
                         VISE_GRADIENT_VERTICAL);
    d.draw_rect_gradient(d.ctx, 0, 0, d.viewport_width, d.viewport_height,
                         .28f, .16f, .25f, 0, .28f, .16f, .25f, .20f * alpha,
                         VISE_GRADIENT_HORIZONTAL);
}

void paint(const vise_draw_api_v1& d, const Layout& layout, const PageView& page,
           float alpha) noexcept
{
    backdrop(d, alpha);
    const float s = layout.scale;
    const auto& list = layout.list;
    const auto text = [&](float x, float y, std::string_view str, float size, int weight,
                          float shade, int align = VISE_TEXT_ALIGN_LEFT) {
        const vise_str_view_t label{str.data(), str.size()};
        d.draw_text_px(d.ctx, x, y, label, std::round(size * s), weight, shade, shade,
                       shade + .025f, alpha, align);
    };

    text(layout.left, layout.top, "PAUSE MENU  /", 34, VISE_TEXT_WEIGHT_SEMIBOLD, .64f);
    text(layout.left, layout.top + 56 * s, "VISE PLUGINS", 112, VISE_TEXT_WEIGHT_BOLD, .97f);
    d.draw_rect_gradient(d.ctx, list.x, layout.top + 200 * s, list.w, std::max(1.f, 4 * s),
                         .94f, .43f, .63f, alpha, .94f, .43f, .63f, 0, VISE_GRADIENT_HORIZONTAL);

    const float row = 128 * s;
    const auto shown = std::min(visible_rows, page.count - page.first);
    for (std::size_t i = 0; i < shown; ++i) {
        const bool selected = page.first + i == page.selected;
        const float y = list.y + static_cast<float>(i) * row;
        const float shade = selected ? .97f : .18f;
        d.draw_rect_gradient(d.ctx, list.x, y, list.w, row, shade, shade, shade + .025f,
                             alpha, shade, shade, shade + .025f, (selected ? .82f : .3f) * alpha,
                             VISE_GRADIENT_HORIZONTAL);
        if (!selected)
            d.draw_rect_gradient(d.ctx, list.x, y, list.w, std::max(1.f, 3 * s),
                                 1, 1, 1, .18f * alpha, 1, 1, 1, 0, VISE_GRADIENT_HORIZONTAL);

        const auto& label = page.labels[i];
        if (d.push_clip_rect && d.pop_clip_rect)
            d.push_clip_rect(d.ctx, list.x, y, list.w - 44 * s, row);
        text(list.x + 44 * s, y + 38 * s, {label.bytes.data(), label.size}, 52,
             selected ? VISE_TEXT_WEIGHT_SEMIBOLD : VISE_TEXT_WEIGHT_REGULAR,
             selected ? .08f : .94f);
        if (d.push_clip_rect && d.pop_clip_rect)
            d.pop_clip_rect(d.ctx);
    }
    if (page.count > visible_rows) {
        const float step = list.h / static_cast<float>(page.count);
        const float x = list.x + list.w + 20 * s;
        d.draw_rect(d.ctx, x, list.y, 7 * s, list.h, 1, 1, 1, .16f * alpha, 0);
        d.draw_rect(d.ctx, x, list.y + static_cast<float>(page.first) * step, 7 * s,
                    visible_rows * step, .94f, .43f, .63f, alpha, 0);
    }
    char count[32]{};
    std::snprintf(count, sizeof(count), "%zu / %zu", page.selected + 1, page.count);
    text(list.x + list.w, list.y + static_cast<float>(shown) * row + 24 * s,
         count, 36, VISE_TEXT_WEIGHT_REGULAR, .69f, VISE_TEXT_ALIGN_RIGHT);

    const auto prompt = [&](Rect box, std::string_view action, std::string_view key) {
        const float width = (page.gamepad ? 64.f : key.size() == 3 ? 104.f : 144.f) * s;
        const float x = box.x + box.w - width;
        const float cy = box.y + box.h * .5f;
        text(x - 22 * s, cy - 20 * s, action, 40, VISE_TEXT_WEIGHT_SEMIBOLD,
             .96f, VISE_TEXT_ALIGN_RIGHT);
        d.draw_rect(d.ctx, x, cy - 32 * s, width, 64 * s, .95f, .95f, .98f, alpha,
                    (page.gamepad ? 32 : 8) * s);
        text(x + width * .5f, cy - 17 * s, key, 34, VISE_TEXT_WEIGHT_BOLD, .08f,
             VISE_TEXT_ALIGN_CENTER);
    };
    prompt(layout.select, "SELECT", page.gamepad ? "A" : "ENTER");
    prompt(layout.back, "BACK", page.gamepad ? "B" : "ESC");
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
    const float enter = std::clamp(static_cast<float>(now - state.opened_at) / 180.f, 0.f, 1.f);
    float ease = 1 - (1 - enter) * (1 - enter) * (1 - enter);
    if (state.closing) {
        // Keep consuming the original press until release, even during a long hold.
        if (held & (Input::back | Input::click))
            state.closing_at = now;
        const float t = std::min(1.f, static_cast<float>(now - state.closing_at) / 140.f);
        if (t >= 1) {
            if (close(true))
                return;
            state.closing = false;
        } else {
            ease *= 1 - t * t * (3 - 2 * t);
        }
    }
    const Layout layout(draw.viewport_width, draw.viewport_height, ease);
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
        if (wheel) {
            const int index = std::clamp(static_cast<int>(page.selected) - wheel,
                                         0, static_cast<int>(page.count) - 1);
            page.selected = static_cast<std::size_t>(index);
        } else if (move == Input::up) {
            page.selected = (page.selected + page.count - 1) % page.count;
        } else if (move == Input::down) {
            page.selected = (page.selected + 1) % page.count;
        } else if ((moved || click) && layout.list.contains(input)) {
            const auto index = state.first + static_cast<std::size_t>(
                (input.y - layout.list.y) / (128 * layout.scale));
            if (index < page.count) {
                page.selected = index;
                accept = click;
            }
        }
        keep_visible();
        const auto& chosen = *items[page.selected];
        state.selection = pause_handle_for_slot(chosen);
        if ((pressed & Input::back) || (click && layout.back.contains(input))) {
            state.closing = true;
            state.closing_at = now;
        } else if (accept || (click && layout.select.contains(input))) {
            // Release native ownership before the plugin activates its own page.
            const auto handle = state.selection;
            if (!close(false))
                return;
            lock.unlock();
            // Plugin HUD callbacks have already run for this frame. Mask the
            // sidebar until the selected page gets its first HUD draw.
            backdrop(draw, ease);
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
