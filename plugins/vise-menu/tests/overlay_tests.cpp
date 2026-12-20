// OverlayD3D11 worker lifecycle, including recovery from a closed overlay HWND.

#include "../src/menu_ui.hpp"
#include "../src/overlay_d3d11.hpp"

#include <atomic>
#include <chrono>
#include <cstdio>
#include <windows.h>

namespace {

int g_failures = 0;

#define CHECK(cond)                                                       \
    do {                                                                  \
        if (!(cond)) {                                                    \
            std::fprintf(stderr, "FAIL (line %d): %s\n", __LINE__, #cond); \
            ++g_failures;                                                 \
        }                                                                 \
    } while (0)

void test_worker_exit_callback_runs_once_per_worker() {
    vise_menu::MenuUi ui;
    vise_menu::OverlayD3D11 overlay;
    std::atomic<int> exits{0};
    auto hud = []() { return vise_menu::HudState{}; };
    auto on_exit = [&exits]() { exits.fetch_add(1, std::memory_order_acq_rel); };

    // A stop straight after start may reach the worker before its loop does;
    // the exit callback still runs.
    CHECK(overlay.start(&ui, hud, {}, on_exit));
    overlay.stop();
    CHECK(!overlay.is_running());
    CHECK(exits.load() == 1);

    // A second worker runs it again, once.
    CHECK(overlay.start(&ui, hud, {}, on_exit));
    overlay.stop();
    CHECK(exits.load() == 2);

    // stop() on a stopped overlay runs nothing more.
    overlay.stop();
    CHECK(exits.load() == 2);
}

void test_no_exit_callback_is_fine() {
    vise_menu::MenuUi ui;
    vise_menu::OverlayD3D11 overlay;
    CHECK(overlay.start(&ui, []() { return vise_menu::HudState{}; }));
    overlay.stop();
    CHECK(!overlay.is_running());
}

template <typename Predicate>
bool wait_for(Predicate&& ready) {
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(10);
    while (std::chrono::steady_clock::now() < end) {
        MSG msg{};
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if (ready()) return true;
        Sleep(16);
    }
    return false;
}

void test_worker_recovers_window_close() {
    const HWND game = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, L"STATIC", L"Game window fixture",
                                     WS_POPUP | WS_VISIBLE, 0, 0, 800, 600,
                                     nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(game != nullptr);
    if (!game) return;

    vise_menu::MenuUi ui;
    vise_menu::OverlayD3D11 overlay;
    std::atomic<bool> menu_reported_open{false};
    std::atomic<int> exits{0};
    CHECK(overlay.start(&ui, [&]() {
        menu_reported_open.store(ui.is_open());
        return vise_menu::HudState{};
    }, {}, [&]() { ++exits; }));
    ui.request_open();

    constexpr auto overlay_class = L"ViseMenuTransparentOverlayClass";
    HWND first = nullptr;
    const bool opened = wait_for([&]() {
        first = FindWindowW(overlay_class, nullptr);
        return first && IsWindowVisible(first) && menu_reported_open.load();
    });
    CHECK(opened);
    if (opened) {
        CHECK(PostMessageW(first, WM_CLOSE, 0, 0));
        CHECK(wait_for([&]() {
            const HWND replacement = FindWindowW(overlay_class, nullptr);
            return replacement && replacement != first && IsWindowVisible(replacement);
        }));
        CHECK(overlay.is_running());
        CHECK(exits.load() == 0);
    }

    // Losing the game HWND must also release the published menu/input state.
    DestroyWindow(game);
    CHECK(wait_for([&]() { return !menu_reported_open.load(); }));
    overlay.stop();
    CHECK(exits.load() == 1);
}

} // namespace

int main() {
    test_worker_exit_callback_runs_once_per_worker();
    test_no_exit_callback_is_fine();
    test_worker_recovers_window_close();
    if (g_failures > 0) {
        std::fprintf(stderr, "vise_menu_overlay_tests FAILED (%d failure(s))\n", g_failures);
        return 1;
    }
    std::puts("vise_menu_overlay_tests PASS");
    return 0;
}
