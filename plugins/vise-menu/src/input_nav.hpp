#pragma once

#include "sdl3_gamepad.hpp"

#include <cstdint>
#include <limits>

namespace vise_menu {

// Clean-room XInput gamepad button bitmasks (documented Windows XInput ABI).
inline constexpr std::uint16_t kXInputDpadUp        = 0x0001u;
inline constexpr std::uint16_t kXInputDpadDown      = 0x0002u;
inline constexpr std::uint16_t kXInputDpadLeft      = 0x0004u;
inline constexpr std::uint16_t kXInputDpadRight     = 0x0008u;
inline constexpr std::uint16_t kXInputStart         = 0x0010u;
inline constexpr std::uint16_t kXInputBack          = 0x0020u;
inline constexpr std::uint16_t kXInputLeftShoulder  = 0x0100u;
inline constexpr std::uint16_t kXInputRightShoulder = 0x0200u;
inline constexpr std::uint16_t kXInputA             = 0x1000u;
inline constexpr std::uint16_t kXInputB             = 0x2000u;
inline constexpr std::uint16_t kXInputX             = 0x4000u;
inline constexpr std::uint16_t kXInputY             = 0x8000u;

enum class GamepadCombo : int {
    RbDpadLeft  = 0, // RB / R1 + D-Pad Left (default)
    RbA         = 1, // RB / R1 + A / Cross
    LbDpadLeft  = 2, // LB / L1 + D-Pad Left
    LbDpadRight = 3, // LB / L1 + D-Pad Right
    Count       = 4,
};

[[nodiscard]] inline const char* gamepad_combo_label(int combo,
                                                     GamepadKind kind = GamepadKind::Xbox) noexcept {
    if (is_playstation_gamepad(kind)) {
        switch (static_cast<GamepadCombo>(combo)) {
            case GamepadCombo::RbA:         return "R1 + Cross";
            case GamepadCombo::LbDpadLeft:  return "L1 + D-Pad Left";
            case GamepadCombo::LbDpadRight: return "L1 + D-Pad Right";
            case GamepadCombo::RbDpadLeft:
            default:                        return "R1 + D-Pad Left";
        }
    }
    switch (static_cast<GamepadCombo>(combo)) {
        case GamepadCombo::RbA:         return "RB + A";
        case GamepadCombo::LbDpadLeft:  return "LB + D-Pad Left";
        case GamepadCombo::LbDpadRight: return "LB + D-Pad Right";
        case GamepadCombo::RbDpadLeft:
        default:                        return "RB + D-Pad Left";
    }
}

[[nodiscard]] inline const char* gamepad_combo_short_hint(int combo,
                                                          GamepadKind kind = GamepadKind::Xbox) noexcept {
    if (is_playstation_gamepad(kind)) {
        switch (static_cast<GamepadCombo>(combo)) {
            case GamepadCombo::RbA:         return "R1+Cross";
            case GamepadCombo::LbDpadLeft:  return "L1+Left";
            case GamepadCombo::LbDpadRight: return "L1+Right";
            case GamepadCombo::RbDpadLeft:
            default:                        return "R1+Left";
        }
    }
    switch (static_cast<GamepadCombo>(combo)) {
        case GamepadCombo::RbA:         return "RB+A";
        case GamepadCombo::LbDpadLeft:  return "LB+Left";
        case GamepadCombo::LbDpadRight: return "LB+Right";
        case GamepadCombo::RbDpadLeft:
        default:                        return "RB+Left";
    }
}

struct RepeatButtonState {
    static constexpr std::int64_t kInitialDelayMs  = 350;
    static constexpr std::int64_t kRepeatIntervalMs = 75;

    bool was_down = false;
    std::int64_t next_repeat_ms = 0;

    void reset() noexcept {
        was_down = false;
        next_repeat_ms = 0;
    }

    [[nodiscard]] bool poll(bool is_down, std::int64_t now_ms, bool allow_repeat) noexcept {
        if (!is_down) {
            was_down = false;
            return false;
        }
        auto sat_add = [](std::int64_t base, std::int64_t delta) noexcept -> std::int64_t {
            constexpr std::int64_t kMax = std::numeric_limits<std::int64_t>::max();
            if (delta > 0 && base > kMax - delta) {
                return kMax;
            }
            return base + delta;
        };
        if (!was_down) {
            was_down = true;
            next_repeat_ms = sat_add(now_ms, kInitialDelayMs);
            return true;
        }
        if (allow_repeat && now_ms >= next_repeat_ms) {
            next_repeat_ms = sat_add(now_ms, kRepeatIntervalMs);
            return true;
        }
        return false;
    }
};

struct GamepadNavActions {
    bool toggle    = false;
    bool up        = false;
    bool down      = false;
    bool left      = false;
    bool right     = false;
    bool page_up   = false;
    bool page_down = false;
    bool select    = false;
    bool back      = false;
    bool secondary = false;

    [[nodiscard]] bool any() const noexcept {
        return toggle || up || down || left || right ||
               page_up || page_down || select || back || secondary;
    }
};

// Pure state machine translating XInput / SDL3 gamepad snapshots into debounced /
// repeatable menu navigation actions with clean chord suppression.
class GamepadNavPoller {
public:
    void reset_all() noexcept {
        toggle_.reset();
        reset_nav();
        suppress_until_release_ = false;
        suppress_key_mask_ = 0u;
    }

    void reset_nav() noexcept {
        up_.reset();
        down_.reset();
        left_.reset();
        right_.reset();
        select_.reset();
        back_.reset();
        secondary_.reset();
        lb_held_ = false;
        lb_chord_used_ = false;
        lb_repeat_ms_ = 0;
        rb_held_ = false;
        rb_chord_used_ = false;
        rb_repeat_ms_ = 0;
    }

    [[nodiscard]] GamepadNavActions poll_snapshot(const GamepadSnapshot& snap,
                                                  bool menu_open,
                                                  bool gamepad_enabled,
                                                  int gamepad_combo,
                                                  std::int64_t now_ms) noexcept {
        if (!snap.connected || !gamepad_enabled) {
            reset_all();
            return GamepadNavActions{};
        }
        // Only fold Left Stick into D-Pad while menu is open so walking with L1 held
        // in-game never accidentally triggers an open chord.
        const std::uint16_t buttons = gamepad_snapshot_to_nav_buttons(snap, menu_open);
        return poll(buttons, menu_open, gamepad_enabled, gamepad_combo, now_ms);
    }

    [[nodiscard]] GamepadNavActions poll(std::uint16_t buttons,
                                         bool menu_open,
                                         bool gamepad_enabled,
                                         int gamepad_combo,
                                         std::int64_t now_ms) noexcept {
        GamepadNavActions out{};
        if (!gamepad_enabled) {
            reset_all();
            return out;
        }

        const std::uint16_t mod_mask = combo_modifier_mask(gamepad_combo);
        const std::uint16_t key_mask = combo_secondary_mask(gamepad_combo);
        const bool mod_held = (buttons & mod_mask) != 0u;
        const bool configured_combo_held = mod_held && ((buttons & key_mask) != 0u);
        // Also accept LB/L1 + D-Pad Right universally so PlayStation & Xbox players can
        // open or close the menu with L1 + D-Pad Right out of the box.
        const bool l1_right_held = ((buttons & kXInputLeftShoulder) != 0u) &&
                                   ((buttons & kXInputDpadRight) != 0u);
        const bool combo_held = configured_combo_held || l1_right_held;

        if (toggle_.poll(combo_held, now_ms, false)) {
            out.toggle = true;
            suppress_until_release_ = true;
            suppress_key_mask_ = configured_combo_held ? key_mask : kXInputDpadRight;
            reset_nav();
            return out;
        }

        if (suppress_until_release_) {
            if (!combo_held && (buttons & suppress_key_mask_) == 0u) {
                suppress_until_release_ = false;
                suppress_key_mask_ = 0u;
            } else {
                reset_nav();
                return out;
            }
        }

        if (!menu_open) {
            reset_nav();
            return out;
        }

        // Suppress the combo's secondary button while its modifier shoulder is held
        // so opening/closing the menu never accidentally triggers nav_left/right/select.
        const bool lb_down     = (buttons & kXInputLeftShoulder) != 0u;
        const bool rb_down     = (buttons & kXInputRightShoulder) != 0u;
        const bool up_down     = (buttons & kXInputDpadUp) != 0u;
        const bool down_down   = (buttons & kXInputDpadDown) != 0u;
        const bool left_down   = ((buttons & kXInputDpadLeft) != 0u) &&
                                 !(mod_held && key_mask == kXInputDpadLeft);
        const bool right_down  = ((buttons & kXInputDpadRight) != 0u) &&
                                 !lb_down &&
                                 !(mod_held && key_mask == kXInputDpadRight);
        const bool select_down = ((buttons & kXInputA) != 0u) &&
                                 !(mod_held && key_mask == kXInputA);
        const bool back_down   = (buttons & kXInputB) != 0u;
        const bool sec_down    = ((buttons & (kXInputX | kXInputY)) != 0u);

        out.up        = up_.poll(up_down, now_ms, true);
        out.down      = down_.poll(down_down, now_ms, true);
        out.left      = left_.poll(left_down, now_ms, true);
        out.right     = right_.poll(right_down, now_ms, true);
        out.select    = select_.poll(select_down, now_ms, false);
        out.back      = back_.poll(back_down, now_ms, false);
        out.secondary = secondary_.poll(sec_down, now_ms, false);

        // Shoulder buttons (L1/LB = Page Up, R1/RB = Page Down) fire on clean tap-release
        // or after initial hold delay when not consumed by a toggle chord, preventing
        // accidental page jumps while initiating RB/R1 or LB/L1 open/close chords.
        out.page_up   = poll_shoulder_page(lb_down, now_ms, lb_held_, lb_chord_used_, lb_repeat_ms_);
        out.page_down = poll_shoulder_page(rb_down, now_ms, rb_held_, rb_chord_used_, rb_repeat_ms_);
        return out;
    }

private:
    static std::int64_t sat_add(std::int64_t base, std::int64_t delta) noexcept {
        constexpr std::int64_t kMax = std::numeric_limits<std::int64_t>::max();
        if (delta > 0 && base > kMax - delta) {
            return kMax;
        }
        return base + delta;
    }

    [[nodiscard]] static bool poll_shoulder_page(bool is_down,
                                                 std::int64_t now_ms,
                                                 bool& was_down,
                                                 bool& chord_or_repeated,
                                                 std::int64_t& next_repeat_ms) noexcept {
        if (is_down) {
            if (!was_down) {
                was_down = true;
                chord_or_repeated = false;
                next_repeat_ms = sat_add(now_ms, RepeatButtonState::kInitialDelayMs);
                return false;
            }
            if (now_ms >= next_repeat_ms) {
                chord_or_repeated = true;
                next_repeat_ms = sat_add(now_ms, RepeatButtonState::kRepeatIntervalMs);
                return true;
            }
            return false;
        }
        const bool fire_tap = was_down && !chord_or_repeated;
        was_down = false;
        chord_or_repeated = false;
        next_repeat_ms = 0;
        return fire_tap;
    }

    [[nodiscard]] static std::uint16_t combo_modifier_mask(int combo) noexcept {
        switch (static_cast<GamepadCombo>(combo)) {
            case GamepadCombo::LbDpadLeft:
            case GamepadCombo::LbDpadRight: return kXInputLeftShoulder;
            case GamepadCombo::RbA:
            case GamepadCombo::RbDpadLeft:
            default:                        return kXInputRightShoulder;
        }
    }

    [[nodiscard]] static std::uint16_t combo_secondary_mask(int combo) noexcept {
        switch (static_cast<GamepadCombo>(combo)) {
            case GamepadCombo::RbA:         return kXInputA;
            case GamepadCombo::LbDpadRight: return kXInputDpadRight;
            case GamepadCombo::LbDpadLeft:
            case GamepadCombo::RbDpadLeft:
            default:                        return kXInputDpadLeft;
        }
    }

    RepeatButtonState toggle_{};
    RepeatButtonState up_{};
    RepeatButtonState down_{};
    RepeatButtonState left_{};
    RepeatButtonState right_{};
    RepeatButtonState select_{};
    RepeatButtonState back_{};
    RepeatButtonState secondary_{};
    bool lb_held_ = false;
    bool lb_chord_used_ = false;
    std::int64_t lb_repeat_ms_ = 0;
    bool rb_held_ = false;
    bool rb_chord_used_ = false;
    std::int64_t rb_repeat_ms_ = 0;
    bool suppress_until_release_ = false;
    std::uint16_t suppress_key_mask_ = 0u;
};

// XInput buttons consumed by vise-menu while open (masked out from game XInputGetState).
inline constexpr std::uint16_t kXInputMenuSuppressMask =
    kXInputDpadUp | kXInputDpadDown | kXInputDpadLeft | kXInputDpadRight |
    kXInputA | kXInputB | kXInputX;

// Pure predicate deciding whether a Win32 virtual-key code should be swallowed
// from the game's WndProc / Raw Input while vise-menu is open (Issue #10).
[[nodiscard]] inline bool should_suppress_game_vk(std::uint32_t vk,
                                                  bool menu_open,
                                                  bool filter_active) noexcept {
    if (!menu_open) {
        return false;
    }

    switch (vk) {
        case 0x26u: // VK_UP
        case 0x28u: // VK_DOWN
        case 0x25u: // VK_LEFT
        case 0x27u: // VK_RIGHT
        case 0x0Du: // VK_RETURN
        case 0x08u: // VK_BACK
        case 0x21u: // VK_PRIOR (PageUp)
        case 0x22u: // VK_NEXT (PageDown)
        case 0x23u: // VK_END
        case 0x24u: // VK_HOME
        case 0x60u: // VK_NUMPAD0
        case 0x62u: // VK_NUMPAD2
        case 0x64u: // VK_NUMPAD4
        case 0x65u: // VK_NUMPAD5
        case 0x66u: // VK_NUMPAD6
        case 0x68u: // VK_NUMPAD8
        case 0xBFu: // VK_OEM_2 ('/')
            return true;
        default:
            break;
    }

    if (filter_active) {
        if ((vk >= 0x30u && vk <= 0x39u) || // '0'-'9'
            (vk >= 0x41u && vk <= 0x5Au) || // 'A'-'Z'
            (vk >= 0x60u && vk <= 0x6Fu) || // Numpad digits & ops
            (vk >= 0xBAu && vk <= 0xDFu) || // OEM punctuation
            vk == 0xE2u ||                  // VK_OEM_102 (ISO <>|)
            vk == 0x20u ||                  // VK_SPACE
            vk == 0x1Bu ||                  // VK_ESCAPE
            vk == 0x2Eu) {                  // VK_DELETE
            return true;
        }
    }

    return false;
}

// Complete list of printable Win32 virtual keys polled by filter / text-input boxes.
inline constexpr int kPrintableFilterVks[] = {
    'A','B','C','D','E','F','G','H','I','J','K','L','M',
    'N','O','P','Q','R','S','T','U','V','W','X','Y','Z',
    '0','1','2','3','4','5','6','7','8','9',
    0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, // VK_NUMPAD0..9
    0x6A, 0x6B, 0x6D, 0x6E, 0x6F,                               // VK_MULTIPLY/ADD/SUBTRACT/DECIMAL/DIVIDE
    0x20,                                                       // VK_SPACE
    0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0,                   // VK_OEM_1..3, PLUS, COMMA, MINUS, PERIOD
    0xDB, 0xDC, 0xDD, 0xDE, 0xDF, 0xE2,                         // VK_OEM_4..8, VK_OEM_102
};

// Portable US-QWERTY fallback mapping for printable ASCII (0x20..0x7E) including
// shifted digits ('@', '!', '#', etc.) and OEM punctuation ('_', '+', '~', etc.).
[[nodiscard]] inline char fallback_filter_char_us(int vk, bool shift) noexcept {
    if (vk >= 'A' && vk <= 'Z') {
        return shift ? static_cast<char>(vk) : static_cast<char>(vk + ('a' - 'A'));
    }
    if (vk >= '0' && vk <= '9') {
        if (!shift) {
            return static_cast<char>(vk);
        }
        static constexpr char kShiftedDigits[10] = {')', '!', '@', '#', '$', '%', '^', '&', '*', '('};
        return kShiftedDigits[vk - '0'];
    }
    if (vk >= 0x60 && vk <= 0x69) {
        return static_cast<char>('0' + (vk - 0x60));
    }
    switch (vk) {
        case 0x6A: return '*';
        case 0x6B: return '+';
        case 0x6D: return '-';
        case 0x6E: return '.';
        case 0x6F: return '/';
        case 0x20: return ' ';
        case 0xBA: return shift ? ':' : ';';
        case 0xBB: return shift ? '+' : '=';
        case 0xBC: return shift ? '<' : ',';
        case 0xBD: return shift ? '_' : '-';
        case 0xBE: return shift ? '>' : '.';
        case 0xBF: return shift ? '?' : '/';
        case 0xC0: return shift ? '~' : '`';
        case 0xDB: return shift ? '{' : '[';
        case 0xDC: return shift ? '|' : '\\';
        case 0xDD: return shift ? '}' : ']';
        case 0xDE: return shift ? '"' : '\'';
        case 0xE2: return shift ? '>' : '<';
        default: return '\0';
    }
}

} // namespace vise_menu
