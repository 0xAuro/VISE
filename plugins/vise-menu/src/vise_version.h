#pragma once

// Single stamp for the VISE Menu build. The header badge and the Live Diagnostics
// row both read this, so a version bump cannot go stale in only one of them.
// Bump kViseVersionMajor / Minor / Patch. The badge and the build sentence are
// formatted from those integers. kViseTargetGameBuild is the supported GTA VI build.

#include <cstddef>

namespace vise_menu {

inline constexpr int kViseVersionMajor = 1;
inline constexpr int kViseVersionMinor = 0;
inline constexpr int kViseVersionPatch = 0;
inline constexpr char kViseTargetGameBuild[] = "1.0.2.1";

constexpr std::size_t version_append_u32(char* dst, std::size_t cap, std::size_t i, unsigned value) noexcept {
    char tmp[10] = {};
    int n = 0;
    unsigned cursor = value;
    do {
        tmp[n] = static_cast<char>('0' + static_cast<int>(cursor % 10u));
        ++n;
        cursor /= 10u;
    } while (cursor != 0u && n < 10);
    for (int k = n - 1; k >= 0; --k) {
        if (i + 1u < cap) {
            dst[i] = tmp[k];
            ++i;
        }
    }
    return i;
}

constexpr std::size_t version_append_lit(char* dst, std::size_t cap, std::size_t i, const char* lit) noexcept {
    if (lit == nullptr) {
        return i;
    }
    for (std::size_t k = 0; lit[k] != '\0'; ++k) {
        if (i + 1u < cap) {
            dst[i] = lit[k];
            ++i;
        }
    }
    return i;
}

struct ViseVersionText {
    char badge[16];
    char build[64];

    constexpr ViseVersionText() noexcept : badge{}, build{} {
        std::size_t b = 0;
        badge[b++] = 'v';
        b = version_append_u32(badge, sizeof(badge), b, static_cast<unsigned>(kViseVersionMajor));
        if (b + 1u < sizeof(badge)) {
            badge[b++] = '.';
        }
        b = version_append_u32(badge, sizeof(badge), b, static_cast<unsigned>(kViseVersionMinor));
        if (b + 1u < sizeof(badge)) {
            badge[b++] = '.';
        }
        b = version_append_u32(badge, sizeof(badge), b, static_cast<unsigned>(kViseVersionPatch));
        if (b < sizeof(badge)) {
            badge[b] = '\0';
        }

        std::size_t i = 0;
        i = version_append_lit(build, sizeof(build), i, "vise-menu ");
        i = version_append_u32(build, sizeof(build), i, static_cast<unsigned>(kViseVersionMajor));
        if (i + 1u < sizeof(build)) {
            build[i++] = '.';
        }
        i = version_append_u32(build, sizeof(build), i, static_cast<unsigned>(kViseVersionMinor));
        if (i + 1u < sizeof(build)) {
            build[i++] = '.';
        }
        i = version_append_u32(build, sizeof(build), i, static_cast<unsigned>(kViseVersionPatch));
        i = version_append_lit(build, sizeof(build), i, " (GTA VI ");
        i = version_append_lit(build, sizeof(build), i, kViseTargetGameBuild);
        if (i + 1u < sizeof(build)) {
            build[i++] = ')';
        }
        if (i < sizeof(build)) {
            build[i] = '\0';
        }
    }
};

inline constexpr ViseVersionText kViseVersionText{};

constexpr bool version_text_contains(const char* hay, const char* needle) noexcept {
    if (needle == nullptr || needle[0] == '\0') {
        return true;
    }
    if (hay == nullptr) {
        return false;
    }
    for (std::size_t i = 0; hay[i] != '\0'; ++i) {
        std::size_t j = 0;
        while (needle[j] != '\0' && hay[i + j] != '\0' && hay[i + j] == needle[j]) {
            ++j;
        }
        if (needle[j] == '\0') {
            return true;
        }
    }
    return false;
}

static_assert(kViseVersionText.badge[0] == 'v');
static_assert(kViseVersionText.badge[1] != '\0');
static_assert(kViseVersionText.build[0] == 'v');
static_assert(version_text_contains(kViseVersionText.build, kViseVersionText.badge + 1));
static_assert(version_text_contains(kViseVersionText.build, kViseTargetGameBuild));
static_assert(version_text_contains(kViseVersionText.build, "vise-menu "));

} // namespace vise_menu
