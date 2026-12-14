#pragma once

#include <cstdint>
#include <optional>

namespace vise_menu {

// Used on the trainer tick only. The HUD receives a copy of the warning.
enum class SaveWarning : uint8_t { none, disguised, save_submitted };

class SaveProtection {
public:
    void observe(bool disguised, std::optional<uint64_t> writes) noexcept;
    [[nodiscard]] bool disguised() const noexcept { return disguised_; }
    [[nodiscard]] SaveWarning warning() const noexcept;

private:
    bool disguised_ = false;
    bool save_submitted_ = false;
    std::optional<uint64_t> last_writes_;
};

} // namespace vise_menu
