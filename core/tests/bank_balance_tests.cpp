#include <vise/cash.hpp>

#include <array>
#include <cstdio>
#include <cstring>
#include <limits>

namespace {

using namespace vise::core;

#define CHECK(expr)                                                         \
    do {                                                                    \
        if (!(expr)) {                                                      \
            std::fprintf(stderr, "%s:%d: %s\n", __func__, __LINE__, #expr);   \
            return 1;                                                       \
        }                                                                   \
    } while (false)

struct FakeInventory {
    bool ready = true;
    int64_t wallet = 25;
    int64_t primary = 81;
    int64_t secondary = 19;
    int wallet_reads = 0;
    std::array<int64_t, 4> hud{};
    int broadcasts = 0;
    uint64_t notified = 0;
};

FakeInventory inventory;

int64_t quantity_sum(void* inv, uint32_t item, uint32_t pathset)
{
    if (inv != &inventory || item != 0x7C407083u)
        return -1;
    switch (pathset) {
    case 0x96F2DE61u:
        ++inventory.wallet_reads;
        return inventory.wallet;
    case 0x545AA73Au:
        return inventory.primary;
    case 0x3CC9BCDCu:
        return inventory.secondary;
    default:
        return -1;
    }
}

} // namespace

int main()
{
    CashNative native;
    native.game.local_inventory = []() -> void* { return inventory.ready ? &inventory : nullptr; };
    native.game.quantity_sum = &quantity_sum;
    native.game.get_cash_total = [] { return inventory.wallet; };
    native.game.get_bank_total = [] { return inventory.primary + inventory.secondary; };
    native.game.get_stash_total = [] { return int64_t{15}; };
    native.game.get_all_total = [] { return inventory.wallet + inventory.primary + inventory.secondary + 15; };
    native.game.hud_wallet_updated = [](int64_t total, int64_t cash, int64_t stash, int64_t bank) {
        inventory.hud = {total, cash, stash, bank};
        ++inventory.broadcasts;
    };
    native.notify_field = [](uint64_t field) noexcept {
        inventory.notified = field;
        return true;
    };

    alignas(8) std::array<int32_t, 24> memory{};
    alignas(8) std::array<uint32_t, 8> klass{};
    klass[6] = 0x8DEBFB98u;
    const auto class_address = reinterpret_cast<uintptr_t>(klass.data());
    std::memcpy(&memory[2], &class_address, sizeof(class_address));
    memory[4] = 25;
    memory[5] = 81;
    const uintptr_t start = reinterpret_cast<uintptr_t>(memory.data());
    native.game.script_memory = &start;
    native.game.script_memory_size = sizeof(memory);

    NativeRegistry registry;
    CHECK(registry.register_native(bank_balance_native_hash, &bank_balance_native, &native,
                                   bank_balance_native_name) == VISE_OK);
    CHECK(registry.register_native(lx_bank_native_hash, &bank_balance_native, &native,
                                   lx_bank_native_name) == VISE_OK);
    CHECK(registry.find_hash_by_name(bank_balance_native_name) == bank_balance_native_hash);
    CHECK(registry.find_hash_by_name(lx_bank_native_name) == lx_bank_native_hash);

    NativeCallContext ctx{};
    CHECK(registry.invoke(bank_balance_native_hash, ctx) == VISE_ERR_INVALID_ARG);
    ctx.arg_count = 1u;
    CHECK(registry.invoke(bank_balance_native_hash, ctx) == VISE_OK);
    CHECK(ctx.return_i64() == 100 && inventory.wallet_reads == 0 && inventory.broadcasts == 0);
    CHECK(memory[5] == 81 && inventory.notified == 0u);

    ctx.args[0] = 1u;
    CHECK(registry.invoke(lx_bank_native_hash, ctx) == VISE_OK && ctx.return_i64() == 100);
    const std::array<int64_t, 4> expected{140, 25, 15, 100};
    CHECK(inventory.hud == expected && inventory.broadcasts == 1);
    CHECK(memory[5] == 100 && inventory.notified == reinterpret_cast<uintptr_t>(&memory[5]));
    CHECK(inventory.primary == 81 && inventory.secondary == 19);

    // Two objects with the same wallet make a direct script-field write unsafe.
    std::memcpy(&memory[8], &class_address, sizeof(class_address));
    memory[10] = 25;
    memory[11] = 81;
    inventory.secondary = 20;
    inventory.notified = 0u;
    CHECK(registry.invoke(bank_balance_native_hash, ctx) == VISE_OK && ctx.return_i64() == 101);
    CHECK(memory[5] == 100 && memory[11] == 81 && inventory.notified == 0u);
    CHECK(inventory.broadcasts == 2 && inventory.hud[3] == 101);

    inventory.ready = false;
    CHECK(registry.invoke(lx_bank_native_hash, ctx) == VISE_OK && ctx.return_i64() == -1);
    CHECK(inventory.broadcasts == 2);
    inventory.ready = true;
    ctx.args[0] = 0u;
    inventory.primary = 0;
    inventory.secondary = 0;
    CHECK(registry.invoke(lx_bank_native_hash, ctx) == VISE_OK && ctx.return_i64() == 0);
    inventory.primary = std::numeric_limits<int64_t>::max();
    inventory.secondary = 1;
    CHECK(registry.invoke(bank_balance_native_hash, ctx) == VISE_OK && ctx.return_i64() == -1);
    return 0;
}
