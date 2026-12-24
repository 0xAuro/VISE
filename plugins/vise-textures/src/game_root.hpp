#pragma once

#include <filesystem>
#include <fstream>
#include <string>

namespace vise_textures {

inline bool has_game_data(const std::filesystem::path& folder) {
    std::error_code ec;
    return folder.is_absolute() && std::filesystem::is_directory(folder / "data" / "ttdb", ec);
}

// Parse a single-line game-dir.txt file used by native runners such as
// LarpSandwich_Native (written by MAKE.cmd beside bin\).
inline std::filesystem::path read_game_dir_txt(const std::filesystem::path& file) {
    std::error_code ec;
    if (!std::filesystem::is_regular_file(file, ec)) {
        return {};
    }
    std::ifstream in(file, std::ios::binary);
    if (!in) {
        return {};
    }
    std::string line;
    if (!std::getline(in, line)) {
        return {};
    }
    if (line.size() >= 3u && static_cast<unsigned char>(line[0]) == 0xEFu &&
        static_cast<unsigned char>(line[1]) == 0xBBu && static_cast<unsigned char>(line[2]) == 0xBFu) {
        line.erase(0, 3);
    }
    while (!line.empty() && (line.back() == '\r' || line.back() == '\n' || line.back() == ' ' || line.back() == '\t')) {
        line.pop_back();
    }
    std::size_t first = 0;
    while (first < line.size() && (line[first] == ' ' || line[first] == '\t')) {
        ++first;
    }
    line.erase(0, first);
    if (line.size() >= 2u && line.front() == '"' && line.back() == '"') {
        line = line.substr(1, line.size() - 2);
    }
    if (line.empty()) {
        return {};
    }
    try {
        return std::filesystem::path(std::u8string(reinterpret_cast<const char8_t*>(line.data()), line.size()));
    } catch (...) {
        return {};
    }
}

}  // namespace vise_textures
