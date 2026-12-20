#include <windows.h>

extern "C" __declspec(dllexport) SHORT WINAPI poll_async(int vk)
{
    return GetAsyncKeyState(vk);
}

extern "C" __declspec(dllexport) SHORT WINAPI poll_key(int vk)
{
    return GetKeyState(vk);
}
