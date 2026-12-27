// The file calls of a runner that reads the texture pools itself. They go through this
// module's own imports, as the runner's do.
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <Windows.h>

#include <cstdint>

extern "C" __declspec(dllexport) HANDLE runner_open(const wchar_t* path, DWORD flags) {
    return CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                       OPEN_EXISTING, flags, nullptr);
}

extern "C" __declspec(dllexport) BOOL runner_read(HANDLE file, std::uint64_t at, void* out, DWORD bytes,
                                                  DWORD* got) {
    OVERLAPPED place{};
    place.Offset = static_cast<DWORD>(at);
    place.OffsetHigh = static_cast<DWORD>(at >> 32u);
    return ReadFile(file, out, bytes, got, &place);
}

extern "C" __declspec(dllexport) BOOL runner_close(HANDLE file) {
    return CloseHandle(file);
}
