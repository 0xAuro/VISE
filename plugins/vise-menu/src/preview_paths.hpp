#pragma once
#include <windows.h>
#include <string>
#include "../../vodka_paths.hpp"
namespace vise_menu::art {
using vise::launcher::env;
using vise::launcher::vodkaFolder;

inline std::wstring under(std::wstring dir) {
    for (int i = 0; i < 5 && !dir.empty(); ++i) {
        auto p = dir + L"\\data\\ttdb\\ui\\ttdb_ui.ttpf";
        DWORD attr = GetFileAttributesW(p.c_str());
        if (attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_DIRECTORY)) return p;
        auto at = dir.find_last_of(L"/\\");
        if (at == std::wstring::npos) break;
        dir.resize(at);
    }
    return {};
}

inline std::wstring storePath(const std::wstring& mods) {
    const auto overrideDir = env(L"VISE_GAME_DIR");
    if (!overrideDir.empty()) return under(overrideDir);
    if (auto p = under(mods); !p.empty()) return p;
    wchar_t buf[4096] = {};
    DWORD n = GetModuleFileNameW(nullptr, buf, 4096);
    if (n && n < 4096) {
        const std::wstring exe(buf, n);
        if (auto p = under(exe.substr(0, exe.find_last_of(L"/\\"))); !p.empty()) return p;
        if (exe.size() >= 9 && !_wcsicmp(exe.c_str() + exe.size() - 9, L"vodka.exe")) {
            if (auto p = under(vodkaFolder()); !p.empty()) return p;
        }
    }
    n = GetCurrentDirectoryW(4096, buf);
    return n && n < 4096 ? under(buf) : std::wstring{};
}

} // namespace vise_menu::art
