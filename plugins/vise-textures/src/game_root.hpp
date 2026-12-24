#pragma once

#include <filesystem>

namespace vise_textures {

inline bool has_game_data(const std::filesystem::path& folder) {
    std::error_code ec;
    return folder.is_absolute() && std::filesystem::is_directory(folder / "data" / "ttdb", ec);
}

}  // namespace vise_textures
