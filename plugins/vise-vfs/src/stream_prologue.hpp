#pragma once

#include <cstdint>
#include <span>
#include <string>

namespace vise_vfs {
inline std::string stream_prologue_mismatch(std::span<const std::uint8_t> observed) {
    std::string message = "strPackfileManager::RegisterStreamingFile prologue mismatch at RVA 0x0258E220; observed=";
    if (observed.empty()) return message + "unreadable";
    constexpr char hex[] = "0123456789ABCDEF";
    for (const auto byte : observed) {
        if (message.back() != '=') message += ' ';
        message += hex[byte >> 4u];
        message += hex[byte & 0xFu];
    }
    return message;
}
}
