#pragma once

// VISE::_ADD_CASH: adds to (or takes from) one of the local player's money
// buckets and returns the new balance.
//
// Lua:
//   local balance = vise.native.call("VISE::_ADD_CASH", "u32,i64->i64", pathset, delta)
//   pathset  the bucket: 0x96F2DE61 wallet (PATHSET_PLAYER_CURRENCY),
//            0x545AA73A bank (PATHSET_PLAYER_CURRENCY_BANK),
//            0xA1768710 stash (PATHSET_PLAYER_CURRENCY_STASH)
//   delta    the amount to add; negative takes money, 0 only reads
//   returns  the new balance (clamped to 0..999,999,999), or -1 when the
//            bucket or the player's inventory is not there
//
// 1.0.2.1 has no MONEY:: natives: money is the inventory item CURRENCY_CASH
// (0x7C407083) with an int64 quantity at +0x18, one per bucket. The item is
// found through the local player's inventory, the item definition of the
// bucket and the inventory's for-each with its find-first callback, and its
// quantity is written.
//
// The money display (HUD, map, wheel menu) shows the HUD script's own copy of
// the wallet and bank totals: two int32 fields of one script object (class
// type 0x8DEBFB98 at +0x18 of its class), bank right after wallet, which the
// script moves only by the game's own bookings. After a booking VISE finds
// that object in script memory by the totals from before the booking, writes
// the new totals and notifies the UI of each changed field, as the script
// does. When no object holds the old totals nothing is written.

#include <vise.h>
#include <vise/native_registry.hpp>

#include <atomic>
#include <cstddef>
#include <cstdint>

namespace vise::core {

inline constexpr uint64_t cash_native_hash = 0x5649534543415331ull; // "VISECAS1"
inline constexpr const char* cash_native_name = "VISE::_ADD_CASH";
inline constexpr uint32_t cash_native_args = 2u; // pathset, delta
inline constexpr uint64_t bank_balance_native_hash = 0x5649534542414E4Bull; // "VISEBANK"
inline constexpr const char* bank_balance_native_name = "VISE::_GET_BANK_BALANCE";
inline constexpr uint64_t lx_bank_native_hash = 0x4C5842414E4B3031ull; // "LXBANK01"
inline constexpr const char* lx_bank_native_name = "VISE::_LX_BANK";
inline constexpr int64_t cash_max_balance = 999999999;

// The game code the native calls. `for_each` hands every item of a
// definition to the callback stored in `context` (`find_first` or our
// multi-stack collector); the context's first field is where the first
// matching item is stored on the `find_first` path.
struct CashGame {
    void* (*local_inventory)() = nullptr;
    const void* (*item_definition)(uint32_t pathset) = nullptr;
    void (*for_each)(void* inventory, const void* definition, void* context) = nullptr;
    void* find_first = nullptr;
    int64_t (*quantity_sum)(void* inventory, uint32_t item, uint32_t pathset) = nullptr;
    // Where the game keeps its script memory's base, and the memory's size.
    const uintptr_t* script_memory = nullptr;
    std::size_t script_memory_size = 0u;

    // Optional 1.0.2.1 helpers resolved when their bytes match:
    // ABI-complete rage::function copy/destroy thunks, multi-stack lookup,
    // inventory-ready check, InventoryManager lookup fallback, $0 wallet credit
    // transaction, and native HUD wallet-updated broadcast.
    void* callback_copy = nullptr;
    void* callback_destroy = nullptr;
    void* (*item_lookup)(const void* items, uint16_t count, uint32_t name_hash,
                         uint32_t variant) = nullptr;
    uint32_t (*inventory_ready)(uint32_t inv_id, uint64_t storage) = nullptr;
    void* const* inventory_manager = nullptr;
    void* (*inventory_by_id)(void* manager, uint32_t inv_id) = nullptr;
    void (*pay_credit)(uint64_t query, uint32_t* tx_id, uint32_t item, int64_t amount,
                       uint32_t reason, const uint8_t* flags) = nullptr;
    const uint32_t* no_transaction_id = nullptr;
    int64_t (*get_cash_total)() = nullptr;
    int64_t (*get_bank_total)() = nullptr;
    int64_t (*get_stash_total)() = nullptr;
    int64_t (*get_all_total)() = nullptr;
    void (*hud_wallet_updated)(int64_t total, int64_t cash, int64_t stash, int64_t bank) = nullptr;
};

// Null when the game's code at the functions used is what 1.0.2.1 has
// there (and `out` is filled in); else why the native is not offered.
const char* resolve_cash(uintptr_t image_base, CashGame& out) noexcept;

using CashLog = void (*)(bool warn, const char* line);
using CashNotifyField = bool (*)(uint64_t field) noexcept;

struct CashNative {
    CashGame game{};
    CashNotifyField notify_field = nullptr;
    CashLog log = nullptr;
    std::atomic<uint64_t> money_field{0u}; // the display's bank field, once found
};

vise_status_t cash_native(void* user, NativeCallContext& ctx) noexcept;
// u32 sync -> i64 combined bank balance, or -1 without a readable inventory.
vise_status_t bank_balance_native(void* user, NativeCallContext& ctx) noexcept;

} // namespace vise::core
