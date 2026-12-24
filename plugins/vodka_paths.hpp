#pragma once

#include <string>
#ifdef _WIN32
#include <windows.h>
#include <cstdio>
#endif

namespace vise::launcher {

// Extract the UTF-8 path, accepting the escaped separators used by VODKA.
inline std::string game_dir_utf8(const std::string& s) {
    auto pos = s.find("\"gameDir\"");
    if (pos == s.npos || (pos = s.find(':', pos + 9)) == s.npos) return {};
    pos = s.find_first_not_of(" \t\r\n",pos + 1);
    if (pos == s.npos || s[pos] != '"') return {};
    std::string path;
    for (++pos; pos < s.size() && s[pos] != '"'; ++pos) {
        if (s[pos] == '\\' && (++pos == s.size() || (s[pos] != '\\' && s[pos] != '/'))) return {};
        if (static_cast<unsigned char>(s[pos]) < 0x20) return {};
        path += s[pos];
    }
    if (pos == s.size() || path.empty()) return {};
    return path;
}

#ifdef _WIN32
inline std::wstring env(const wchar_t* name) {
    const DWORD n = GetEnvironmentVariableW(name, nullptr, 0);
    if (!n || n > 32768) return {};
    std::wstring s(n, 0);
    const DWORD len = GetEnvironmentVariableW(name, s.data(), n);
    if (len >= n) return {};
    s.resize(len);
    return s;
}

// Vodka keeps the game in a separate directory. Read just the gameDir
// string from its local launcher settings. Never modify launcher settings.
inline std::wstring vodkaFolder() {
    const auto app = env(L"APPDATA");
    if (app.empty()) return {};
    FILE* f = nullptr;
    _wfopen_s(&f, (app + L"\\app.skuza.vodka\\launcher-config.json").c_str(), L"rb");
    if (!f) return {};
    std::string s(65536, 0);
    const size_t read = fread(s.data(), 1, s.size(), f);
    s.resize(read);
    fclose(f);
    const auto path = game_dir_utf8(s);
    if (path.empty()) return {};
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path.data(), int(path.size()), nullptr, 0);
    if (!n) return {};
    std::wstring dir(n, 0);
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path.data(), int(path.size()), dir.data(), n);
    return dir;
}

#endif
} // namespace vise::launcher
