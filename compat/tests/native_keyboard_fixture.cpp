#include <windows.h>
#include <atomic>

// Emulate a slow disconnected slot. Record where it was queried so the
// regression test does not depend on wall-clock scheduling of its own tick.
static std::atomic<DWORD> driver_thread{};

extern "C" __declspec(dllexport) DWORD WINAPI vise_xinput_get_compat_state(DWORD index, void*)
{
    if (!index) {
        driver_thread.store(GetCurrentThreadId());
        Sleep(24);
    }
    return ERROR_DEVICE_NOT_CONNECTED;
}

extern "C" __declspec(dllexport) DWORD WINAPI driver_thread_id()
{
    return driver_thread.load();
}

extern "C" __declspec(dllexport) SHORT WINAPI poll_async(int vk)
{
    return GetAsyncKeyState(vk);
}

extern "C" __declspec(dllexport) SHORT WINAPI poll_key(int vk)
{
    return GetKeyState(vk);
}
