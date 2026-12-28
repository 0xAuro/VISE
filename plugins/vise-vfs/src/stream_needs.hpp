#pragma once

// Textures a loose stream file needs (`<file>.needs`, #606).
//
// A loose `.zft` / `.zdr` / `.zdd` has no external texture list of its own. When it
// replaces a stock asset, vise-vfs keeps the stock entry's list (TOC column
// 0x97C27D974803FFEC); a new asset has none. A stock texture that only the loose model
// draws with is then never loaded, and the model shows a placeholder.
//
// A sidecar next to the stream file lists such textures by their 64-bit key, one per
// line. While the file's streaming slot is loaded, vise-vfs holds the base mips of
// those textures through the title's texture sets, the same call vise-textures makes
// for added textures (residency.hpp), and lets them go when the slot is unloaded. The
// stock list, where there is one, stays as it is: the sidecar adds to it.
//
// Everything here is portable; the title's calls come in through an `Ops` object.

#include "stream_index.hpp"

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <span>
#include <string>
#include <string_view>
#include <unordered_set>
#include <utility>
#include <vector>

namespace vise_vfs {

inline constexpr std::size_t kNeedsMaxBytes = 256u * 1024u;
inline constexpr std::size_t kNeedsMaxKeys = 4096u;
// One texture set holds at most this many keys (residency.hpp: BaseMipSet::max_keys).
inline constexpr std::size_t kNeedsKeysPerSet = 256u;
inline constexpr uint32_t kNeedsNoHandle = 0x80000000u;

struct NeedsParse {
    std::vector<uint64_t> keys;  // in file order, without repeats
    std::size_t repeats = 0u;
    std::string error;           // empty when the file is good
};

// One key per line: up to 16 hex digits, with or without `0x`. `#` starts a comment;
// blank lines and spaces around a key are allowed. Any other line rejects the file.
[[nodiscard]] inline NeedsParse parse_needs(std::string_view text) {
    NeedsParse out;
    if (text.size() > kNeedsMaxBytes) {
        out.error = "larger than 256 KiB";
        return out;
    }
    std::unordered_set<uint64_t> seen;
    std::size_t line_no = 0u;
    while (!text.empty()) {
        ++line_no;
        const auto end = text.find('\n');
        std::string_view line = text.substr(0u, end);
        text = end == std::string_view::npos ? std::string_view{} : text.substr(end + 1u);
        if (const auto hash = line.find('#'); hash != std::string_view::npos) {
            line = line.substr(0u, hash);
        }
        while (!line.empty() && (line.front() == ' ' || line.front() == '\t' || line.front() == '\r' ||
                                 line.front() == '\xEF' || line.front() == '\xBB' || line.front() == '\xBF')) {
            line.remove_prefix(1u);  // spaces, and a UTF-8 byte order mark on the first line
        }
        while (!line.empty() && (line.back() == ' ' || line.back() == '\t' || line.back() == '\r')) {
            line.remove_suffix(1u);
        }
        if (line.empty()) {
            continue;
        }
        if (line.size() > 2u && line[0] == '0' && (line[1] == 'x' || line[1] == 'X')) {
            line.remove_prefix(2u);
        }
        uint64_t key = 0u;
        bool ok = !line.empty() && line.size() <= 16u;
        for (const char c : line) {
            uint64_t digit = 0u;
            if (c >= '0' && c <= '9') {
                digit = static_cast<uint64_t>(c - '0');
            } else if (c >= 'a' && c <= 'f') {
                digit = static_cast<uint64_t>(c - 'a') + 10u;
            } else if (c >= 'A' && c <= 'F') {
                digit = static_cast<uint64_t>(c - 'A') + 10u;
            } else {
                ok = false;
                break;
            }
            key = (key << 4u) | digit;
        }
        if (!ok || key == 0u) {
            out.keys.clear();
            out.error = "line " + std::to_string(line_no) + " is not a 64-bit texture key";
            return out;
        }
        if (!seen.insert(key).second) {
            ++out.repeats;
            continue;
        }
        if (out.keys.size() >= kNeedsMaxKeys) {
            out.keys.clear();
            out.error = "more than 4096 keys";
            return out;
        }
        out.keys.push_back(key);
    }
    if (out.keys.empty()) {
        out.error = "no keys";
    }
    return out;
}

struct NeedsList {
    std::string stream_path;  // the stream file's StreamEntry::local_utf8_path
    std::vector<uint64_t> keys;
};

// The stream file a sidecar belongs to: its path without `.needs`.
[[nodiscard]] inline std::string needs_target(std::string_view sidecar) {
    const std::string_view suffix = ".needs";
    if (sidecar.size() <= suffix.size()) {
        return {};
    }
    const auto tail = sidecar.substr(sidecar.size() - suffix.size());
    for (std::size_t i = 0u; i < suffix.size(); ++i) {
        const char c = tail[i] >= 'A' && tail[i] <= 'Z' ? static_cast<char>(tail[i] - 'A' + 'a') : tail[i];
        if (c != suffix[i]) {
            return {};
        }
    }
    return std::string(sidecar.substr(0u, sidecar.size() - suffix.size()));
}

// Reads the sidecars of a scan. `entries` are StreamIndex::snapshot_entries() (sorted by
// path). A sidecar is used only when its stream file is one of them and has a type that
// draws with textures; every other case gets one line in `messages`.
[[nodiscard]] inline std::vector<NeedsList> load_needs(const std::vector<std::string>& sidecars,
                                                       const std::vector<StreamEntry>& entries,
                                                       std::vector<std::string>& messages) {
    std::vector<NeedsList> lists;
    for (const auto& sidecar : sidecars) {
        const std::string target = needs_target(sidecar);
        const auto it = std::lower_bound(entries.begin(), entries.end(), target,
                                         [](const StreamEntry& e, const std::string& p) {
                                             return e.local_utf8_path < p;
                                         });
        if (target.empty() || it == entries.end() || it->local_utf8_path != target) {
            messages.push_back(sidecar + ": no stream file " + target + " is used; ignored");
            continue;
        }
        const auto ext = it->ext;
        if (ext != "zft" && ext != "zdr" && ext != "zdd") {
            messages.push_back(sidecar + ": only .zft, .zdr and .zdd files take a texture list; ignored");
            continue;
        }
        std::ifstream in(std::filesystem::path(std::u8string(
                             reinterpret_cast<const char8_t*>(sidecar.data()), sidecar.size())),
                         std::ios::binary);
        std::string text;
        if (in) {
            text.resize(kNeedsMaxBytes + 1u);
            in.read(text.data(), static_cast<std::streamsize>(text.size()));
            text.resize(static_cast<std::size_t>(in.gcount()));
        }
        if (!in && !in.eof()) {
            messages.push_back(sidecar + ": cannot be read; ignored");
            continue;
        }
        auto parsed = parse_needs(text);
        if (!parsed.error.empty()) {
            messages.push_back(sidecar + ": " + parsed.error + "; ignored");
            continue;
        }
        lists.push_back(NeedsList{target, std::move(parsed.keys)});
    }
    return lists;
}

// Whether the slot of `entry` holds the loose file (and not the stock asset).
[[nodiscard]] inline bool needs_slot_is_ours(const StreamEntry& entry) noexcept {
    return valid_stream_index(entry.str_index) &&
           (entry.state == StreamEntryState::InterceptedAtMount ||
            entry.state == StreamEntryState::ReplacedLate ||
            entry.state == StreamEntryState::RegisteredAddon);
}

// Holds the base mips of each list's textures while its stream file's slot is loaded.
// `Ops` gives the title's calls (all on the title thread):
//   uint64_t owner()                    the texture-set manager instance; handles belong to it
//   bool is_loaded(uint32_t str_index)
//   bool known(uint64_t key)            the title's texture directory has the key
//   bool has_room(std::size_t count)    the set pools can take a set of `count` keys
//   uint32_t request(std::span<const uint64_t>)  a set handle, kNeedsNoHandle on failure
//   void release(uint32_t handle)
//   bool faulted()                      a call faulted: stop calling
class NeedsResidency {
public:
    void reset(std::vector<NeedsList> lists) {
        held_.clear();
        held_.reserve(lists.size());
        for (auto& list : lists) {
            Held h;
            h.path = std::move(list.stream_path);
            h.keys = std::move(list.keys);
            held_.push_back(std::move(h));
        }
        generation_ = 0u;
        mapped_ = false;
    }

    [[nodiscard]] std::size_t lists() const noexcept { return held_.size(); }

    [[nodiscard]] std::size_t held_sets() const noexcept {
        std::size_t n = 0u;
        for (const auto& h : held_) {
            for (const auto& set : h.sets) {
                n += set.handle != kNeedsNoHandle ? 1u : 0u;
            }
        }
        return n;
    }

    template <typename Ops>
    void update(const StreamIndex& index, Ops& ops, std::vector<std::string>& log) {
        if (held_.empty() || ops.faulted()) {
            return;
        }
        map(index);
        const uint64_t owner = ops.owner();
        for (auto& h : held_) {
            if (h.owner != owner) {
                // Another manager instance: the handles are gone with the old one.
                for (auto& set : h.sets) {
                    set.handle = kNeedsNoHandle;
                }
            }
            StreamEntry entry{};
            const bool ours = h.entry != kNoEntry && index.get_entry(h.entry, entry, &generation_) &&
                              needs_slot_is_ours(entry);
            const bool loaded = ours && ops.is_loaded(entry.str_index);
            if (ops.faulted()) {
                return;
            }
            if (!loaded) {
                release(h, ops);
                continue;
            }
            if (h.sets.empty() && !make_sets(h, ops, log)) {
                continue;
            }
            bool requested_now = false;
            for (auto& set : h.sets) {
                if (set.handle != kNeedsNoHandle) {
                    continue;
                }
                if (!ops.has_room(set.keys.size())) {
                    break;
                }
                set.handle = ops.request(std::span<const uint64_t>(set.keys));
                if (ops.faulted()) {
                    return;
                }
                if (set.handle == kNeedsNoHandle) {
                    break;
                }
                h.owner = owner;
                requested_now = true;
            }
            if (requested_now && !h.logged) {
                h.logged = true;
                std::size_t count = 0u;
                for (const auto& set : h.sets) {
                    count += set.keys.size();
                }
                log.push_back(h.path + ": holding the base mips of " + std::to_string(count) +
                              " texture(s) from its .needs while it is loaded");
            }
        }
    }

    template <typename Ops>
    void release_all(Ops& ops) {
        const uint64_t owner = held_.empty() || ops.faulted() ? 0u : ops.owner();
        for (auto& h : held_) {
            if (h.owner == owner) {
                release(h, ops);
            }
            for (auto& set : h.sets) {
                set.handle = kNeedsNoHandle;
            }
        }
    }

private:
    static constexpr std::size_t kNoEntry = static_cast<std::size_t>(-1);

    struct Set {
        std::vector<uint64_t> keys;
        uint32_t handle = kNeedsNoHandle;
    };

    struct Held {
        std::string path;
        std::vector<uint64_t> keys;
        std::vector<Set> sets;  // made once the slot first loads
        std::size_t entry = kNoEntry;
        uint64_t owner = 0u;
        bool logged = false;
    };

    void map(const StreamIndex& index) {
        if (mapped_ && generation_ == index.generation()) {
            return;
        }
        const auto entries = index.snapshot_entries(&generation_);
        for (auto& h : held_) {
            const auto it = std::lower_bound(entries.begin(), entries.end(), h.path,
                                             [](const StreamEntry& e, const std::string& p) {
                                                 return e.local_utf8_path < p;
                                             });
            h.entry = it != entries.end() && it->local_utf8_path == h.path
                          ? static_cast<std::size_t>(it - entries.begin())
                          : kNoEntry;
        }
        mapped_ = true;
    }

    // Keys the title does not know are left out once, with one line: by the time the
    // model is loaded, its own textures' directory is. With none known, try again later.
    template <typename Ops>
    static bool make_sets(Held& h, Ops& ops, std::vector<std::string>& log) {
        std::vector<uint64_t> known;
        std::vector<uint64_t> unknown;
        for (const auto key : h.keys) {
            (ops.known(key) ? known : unknown).push_back(key);
            if (ops.faulted()) {
                return false;
            }
        }
        if (known.empty()) {
            return false;
        }
        if (!unknown.empty()) {
            std::string line = h.path + ": " + std::to_string(unknown.size()) +
                               " texture key(s) of its .needs are not in the title's texture directory; left out:";
            for (std::size_t i = 0u; i < unknown.size() && i < 8u; ++i) {
                char hex[20];
                std::snprintf(hex, sizeof(hex), " %016llx", static_cast<unsigned long long>(unknown[i]));
                line += hex;
            }
            if (unknown.size() > 8u) {
                line += " ...";
            }
            log.push_back(std::move(line));
        }
        for (std::size_t at = 0u; at < known.size(); at += kNeedsKeysPerSet) {
            const auto end = std::min(known.size(), at + kNeedsKeysPerSet);
            h.sets.push_back(Set{std::vector<uint64_t>(known.begin() + static_cast<std::ptrdiff_t>(at),
                                                       known.begin() + static_cast<std::ptrdiff_t>(end)),
                                 kNeedsNoHandle});
        }
        h.keys = std::move(known);
        return true;
    }

    template <typename Ops>
    static void release(Held& h, Ops& ops) {
        for (auto& set : h.sets) {
            if (set.handle != kNeedsNoHandle && !ops.faulted()) {
                ops.release(set.handle);
            }
            set.handle = kNeedsNoHandle;
        }
    }

    std::vector<Held> held_;
    uint64_t generation_ = 0u;
    bool mapped_ = false;
};

} // namespace vise_vfs
