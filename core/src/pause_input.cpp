#include "pause_input.hpp"

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <Xinput.h>

namespace vise::core {
namespace {
using Input = offline::Core::PauseInput;

// Use the game's SDL3 instance. Never close a controller borrowed from the game.
uint32_t sdl_buttons() noexcept
{
    const HMODULE module = GetModuleHandleW(L"SDL3.dll");
    if (!module)
        return 0;
    static const auto list = reinterpret_cast<uint32_t* (*)(int*)>(
        GetProcAddress(module, "SDL_GetGamepads"));
    static const auto lookup = reinterpret_cast<void* (*)(uint32_t)>(
        GetProcAddress(module, "SDL_GetGamepadFromID"));
    static const auto open = reinterpret_cast<void* (*)(uint32_t)>(
        GetProcAddress(module, "SDL_OpenGamepad"));
    static const auto close = reinterpret_cast<void (*)(void*)>(
        GetProcAddress(module, "SDL_CloseGamepad"));
    static const auto button = reinterpret_cast<bool (*)(void*, int)>(
        GetProcAddress(module, "SDL_GetGamepadButton"));
    static const auto axis = reinterpret_cast<int16_t (*)(void*, int)>(
        GetProcAddress(module, "SDL_GetGamepadAxis"));
    static const auto release = reinterpret_cast<void (*)(void*)>(
        GetProcAddress(module, "SDL_free"));
    if (!list || !lookup || !button || !axis || !release)
        return 0;

    uint32_t result = 0;
    int count = 0;
    auto* ids = list(&count);
    if (!ids)
        return 0;
    for (int i = 0; i < count; ++i) {
        void* pad = lookup(ids[i]);
        const bool borrowed = pad != nullptr;
        if (!borrowed && open && close)
            pad = open(ids[i]);
        if (!pad)
            continue;
        // SDL_GAMEPAD_BUTTON_DPAD_UP/DOWN, SOUTH/EAST and left stick Y.
        const auto y = axis(pad, 1);
        if (button(pad, 11) || y < -14000) result |= Input::up;
        if (button(pad, 12) || y > 14000) result |= Input::down;
        if (button(pad, 0)) result |= Input::accept;
        if (button(pad, 1)) result |= Input::back;
        if (!borrowed)
            close(pad);
    }
    release(ids);
    return result;
}
} // namespace

offline::Core::PauseInput sample_pause_input(const vise_draw_api_v1& draw) noexcept
{
    Input input{};
    const HWND window = GetForegroundWindow();
    DWORD pid = 0;
    if (!window || !GetWindowThreadProcessId(window, &pid) || pid != GetCurrentProcessId())
        return input;

    input.pad = sdl_buttons();
    for (DWORD index = 0; index < XUSER_MAX_COUNT; ++index) {
        XINPUT_STATE state{};
        if (XInputGetState(index, &state) != ERROR_SUCCESS)
            continue;
        const auto& pad = state.Gamepad;
        if ((pad.wButtons & XINPUT_GAMEPAD_DPAD_UP) || pad.sThumbLY > 14000)
            input.pad |= Input::up;
        if ((pad.wButtons & XINPUT_GAMEPAD_DPAD_DOWN) || pad.sThumbLY < -14000)
            input.pad |= Input::down;
        if (pad.wButtons & XINPUT_GAMEPAD_A) input.pad |= Input::accept;
        if (pad.wButtons & XINPUT_GAMEPAD_B) input.pad |= Input::back;
    }
    const auto down = [](int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; };
    if (down(VK_UP) || down('W')) input.held |= Input::up;
    if (down(VK_DOWN) || down('S')) input.held |= Input::down;
    if (down(VK_RETURN) || down(VK_SPACE)) input.held |= Input::accept;
    if (down(VK_ESCAPE) || down(VK_BACK) || down(VK_RBUTTON)) input.held |= Input::back;
    if (down(VK_LBUTTON)) input.held |= Input::click;
    POINT point{};
    RECT rect{};
    if (GetCursorPos(&point) && ScreenToClient(window, &point) && GetClientRect(window, &rect) &&
        rect.right > 0 && rect.bottom > 0) {
        input.x = static_cast<float>(point.x) * draw.viewport_width / static_cast<float>(rect.right);
        input.y = static_cast<float>(point.y) * draw.viewport_height / static_cast<float>(rect.bottom);
    }
    return input;
}
} // namespace vise::core
#endif
