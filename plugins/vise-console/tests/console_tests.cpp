#include "console_engine.hpp"

#include <algorithm>
#include <iostream>
#include <stdexcept>

VISE_PLUGIN_ENTRY(const vise_host_api_v1*, vise_plugin_info_v1*);
VISE_PLUGIN_SHUTDOWN(const vise_host_api_v1*);

namespace {
using namespace vise::console;
constexpr uint64_t raw = 0x123456789ABCDEF0ull;
constexpr uint64_t player = 0x6471F11FF69D8A77ull;

#define CHECK(test) do { if (!(test)) throw std::runtime_error( \
    std::to_string(__LINE__) + ": " #test); } while (false)

bool contains(const Engine& e, std::string_view text)
{
    const auto lines = e.visible();
    return std::any_of(lines.begin(), lines.end(), [&](const auto& line) {
        return line.find(text) != line.npos;
    });
}

void run(Engine& e, const std::string& line)
{
    e.submit(line);
    e.drain();
}

void catalogTests(const std::filesystem::path& path)
{
    Engine e({});
    CHECK(e.catalog.load(path));
    CHECK(e.catalog.size() >= 6800);
    CHECK(e.catalog.resolve("player::Player_Ped_Id").hash == player);
    CHECK(e.catalog.resolve("player_ped_id").hash == player);
    CHECK(e.catalog.resolve("0x123456789abcdef0").hash == raw);
    CHECK(e.catalog.resolve("IS_SPECIAL_ABILITY_ENABLED").hint == "h,i32->b");
    const auto matches = e.catalog.complete("ped");
    CHECK(matches.size() > 100);
    auto middle = std::partition_point(matches.begin(), matches.end(), [](const auto& name) {
        return name.starts_with("PED") || name.find("::PED") != name.npos;
    });
    CHECK(middle != matches.end() && middle != matches.begin());
    CHECK(std::is_sorted(matches.begin(), middle));
    CHECK(std::is_sorted(middle, matches.end()));
    run(e, "find player_ped_id");
    CHECK(contains(e, "PLAYER::PLAYER_PED_ID (0x6471F11FF69D8A77)"));
    std::ofstream("ambiguous.json") << R"({"schema":"vise.native_map.v1","build":"test","natives":[
        {"name":"A::TEST","hash":"0x0000000000000001"},
        {"name":"B::TEST","hash":"0x0000000000000002"}]})";
    CHECK(e.catalog.load("ambiguous.json"));
    Completion tab;
    std::string input = "tes";
    tab.update(e.catalog, input);
    tab.cycle(input);
    CHECK(input == "A::TEST");
    tab.cycle(input);
    CHECK(input == "B::TEST");
    tab.cycle(input);
    CHECK(input == "A::TEST");
    run(e, "test");
    CHECK(contains(e, "ambiguous: A::TEST B::TEST"));
}

uint32_t bits(float f) { return std::bit_cast<uint32_t>(f); }

void argumentTests()
{
    int calls = 0;
    Engine e([&](uint64_t hash, vise::NativeCall& c) {
        CHECK(hash == raw);
        const auto& a = c.ctx.args;
        CHECK(c.ctx.size == sizeof(c.ctx) && c.ctx.arg_count == 15);
        CHECK(a[0] == UINT64_MAX && a[1] == bits(2.5f) && a[2] == 1 && a[3] == 0);
        CHECK(std::string_view(reinterpret_cast<const char*>(a[4])) == "hello world");
        CHECK(a[5] == 0xFEED && a[6] == 0x072B3FF4 && a[7] == 0xB2106F480E0DA5D6ull);
        CHECK(a[8] == bits(1) && a[9] == bits(-2) && a[10] == bits(3.5f));
        CHECK(a[11] == UINT64_MAX && a[14] % 16 == 0);
        *reinterpret_cast<int32_t*>(a[12]) = -42;
        *reinterpret_cast<float*>(a[13]) = 4.25f;
        *reinterpret_cast<vise::Vec3*>(a[14]) = {7, 8, 9};
        c.ctx.return_count = 1;
        c.ctx.returns[0] = UINT64_MAX;
        ++calls;
        return VISE_OK;
    });
    CHECK(e.open_log("console-test.log"));
    e.submit(R"(0x123456789ABCDEF0 -1 2.5 true false "hello world" 0xFEED joaat("PLAYER_JASON") mm3("ADDER") vec3(1, -2, 3.5) 18446744073709551615 out:int out:float out:vec3)");
    CHECK(calls == 0);
    e.drain();
    CHECK(calls == 1);
    CHECK(contains(e, "out:int = -42") && contains(e, "out:float = 4.25"));
    CHECK(contains(e, "out:vec3 = vec3(7, 8, 9)"));
    std::ifstream log("console-test.log");
    std::string text(std::istreambuf_iterator<char>{log}, {});
    CHECK(text.find("hello world") != text.npos && text.find("i64=-1, f32=") != text.npos);
    run(e, "hash adder");
    CHECK(contains(e, "joaat=0xB779A091  mm3_64=0xB2106F480E0DA5D6"));
    run(e, "0x123456789ABCDEF0 vec3(1, 2)");
    run(e, "0x123456789ABCDEF0 \"oops");
    run(e, "0x123456789ABCDEF0 1.2bad");
    std::string longLine = "0x123456789ABCDEF0";
    for (int i = 0; i < 33; ++i)
        longLine += " 0";
    run(e, longLine);
    CHECK(calls == 1 && contains(e, "! too many argument slots"));
}

void variableTests(const std::filesystem::path& profile)
{
    int peds = 0, direct = 0;
    Catalog names;
    CHECK(names.load(profile));
    const auto veh = names.resolve("GET_VEHICLE_PED_IS_USING").hash;
    const auto pos = names.resolve("GET_ENTITY_COORDS").hash;
    Engine e([&](uint64_t hash, vise::NativeCall& c) {
        auto& ctx = c.ctx;
        ctx.return_count = 2;
        if (hash == player) {
            ++peds;
            ctx.returns[0] = 11;
            ctx.returns[1] = 22;
        } else if (hash == veh || hash == pos) {
            CHECK(ctx.arg_count == 3 && ctx.args[0] == 11 && ctx.args[1] == 22);
            CHECK(ctx.args[2] == static_cast<uint64_t>(hash == pos));
            ctx.returns[0] = hash == veh ? 33 : bits(1) | (uint64_t(bits(2)) << 32);
            ctx.returns[1] = hash == veh ? 44 : bits(3);
        } else {
            CHECK(hash == raw);
            if (direct == 1) {
                constexpr uint64_t expected[] = {11, 22, 33, 44, 11, 22, 0x3f800000,
                                                 0x40000000, 0x40400000, 7, 99, 99};
                CHECK(ctx.arg_count == std::size(expected));
                CHECK(std::equal(std::begin(expected), std::end(expected), ctx.args));
            }
            ctx.returns[0] = 99;
            ++direct;
        }
        return VISE_OK;
    });
    e.catalog = std::move(names);
    e.submit("0x123456789ABCDEF0");
    e.submit("set x = 7");
    e.submit("0x123456789ABCDEF0 me veh me pos x $last $_");
    e.submit("vars");
    e.drain();
    CHECK(direct == 2 && peds == 1 && contains(e, "x = 0x0000000000000007"));
    run(e, "pos");
    CHECK(peds == 2 && contains(e, "vec3(1, 2, 3)"));
}

void bufferTests()
{
    size_t read = 0;
    Engine e({}, [&](uint64_t address, std::span<uint8_t> data) {
        if (address != 0x1010)
            return false;
        read = data.size();
        data.front() = 'A';
        return true;
    }, [](const auto& name) { return name == "module" ? 0x1000u : 0u; });
    run(e, "peek module+0x10 999");
    CHECK(read == 256 && contains(e, "41 00 00") && contains(e, "|A..."));
    run(e, "peek 0x1010 0");
    CHECK(read == 1);
    run(e, "peek 0x2000");
    run(e, "peek 0xffffffffffffffff 2");
    CHECK(contains(e, "unreadable range") && contains(e, "address overflow"));
    run(e, "clear");
    CHECK(e.visible().empty());
    for (int i = 0; i < 150; ++i)
        e.submit("hash " + std::to_string(i));
    e.drain();
    CHECK(e.visible().size() == 256);
    CHECK(e.navigate(-1, "draft") == "hash 149");
    CHECK(e.navigate(1, "") == "draft");
    for (int i = 0; i < 64; ++i)
        e.navigate(-1, "");
    CHECK(e.navigate(-1, "") == "hash 86");
    e.scroll(2);
    CHECK(e.visible(2).front() == "> hash 148");
    e.scroll(-2);
    CHECK(e.visible(2).front() == "> hash 149");
}

struct Fixture {
    vise_key_fn key{};
    vise_hud_fn hud{};
    vise_tick_fn tick{};
    int removed = 0;
    int calls = 0;
    int labels = 0;
    std::string rendered;
};

void pluginTests()
{
    Fixture f;
    vise_host_api_v1 api{};
    api.ctx = &f;
    api.size = offsetof(vise_host_api_v1, register_pause_entry);
    api.abi_major = 1;
    api.abi_minor = 4;
    api.register_key = [](void* p, vise_key_fn fn, void*, vise_handle_t* h) {
        static_cast<Fixture*>(p)->key = fn;
        h->id = 1;
        return VISE_OK;
    };
    api.register_tick = [](void* p, vise_tick_fn fn, void*, vise_handle_t* h) {
        static_cast<Fixture*>(p)->tick = fn;
        h->id = 2;
        return VISE_OK;
    };
    api.register_hud = [](void* p, vise_hud_fn fn, void*, vise_handle_t* h) {
        static_cast<Fixture*>(p)->hud = fn;
        h->id = 3;
        return VISE_OK;
    };
    api.unregister_key = api.unregister_hud = api.unregister_tick = [](void* p, vise_handle_t) {
        ++static_cast<Fixture*>(p)->removed;
        return VISE_OK;
    };
    api.invoke_native = [](void* p, uint64_t hash, vise_native_ctx_v1*) {
        if (hash == raw)
            ++static_cast<Fixture*>(p)->calls;
        return VISE_OK;
    };
    vise_plugin_info_v1 info{};
    CHECK(vise_plugin_init(&api, &info) == VISE_OK && info.abi_minor == 4);
    CHECK(f.key && f.tick && f.hud);
    f.key(nullptr, 0xC0, 1, 0);
    vise_draw_api_v1 d{};
    d.size = sizeof(d);
    d.ctx = &f;
    d.viewport_width = 1280;
    d.viewport_height = 720;
    d.draw_rect = [](void*, float, float, float, float, float, float, float, float, float) {};
    d.draw_text = [](void* p, float, float, vise_str_view_t text, float, float, float, float, float, int32_t) {
        auto& fixture = *static_cast<Fixture*>(p);
        ++fixture.labels;
        fixture.rendered += vise::view(text);
    };
    f.hud(nullptr, &d);
    CHECK(f.labels > 0);
#ifdef _WIN32
    auto type = [&](std::string_view line) {
        for (char c : line)
            f.key(nullptr, static_cast<uint32_t>(c), 1, 0);
        f.key(nullptr, 13, 1, 0);
    };
    type("0X123456789ABCDEF0");
    CHECK(!f.calls);
    f.tick(nullptr, 0);
    CHECK(f.calls == 1);
    const char sample[] = "VISE";
    type("PEEK " + std::to_string(reinterpret_cast<uintptr_t>(sample)) + " 4");
    type("PEEK 1 4");
    f.tick(nullptr, 0);
    f.hud(nullptr, &d);
    CHECK(f.rendered.find("|VISE|") != std::string::npos);
    CHECK(f.rendered.find("unreadable range") != std::string::npos);
    f.key(nullptr, 27, 1, 0);
    f.labels = 0;
    f.hud(nullptr, &d);
    CHECK(f.labels == 0);
#endif
    vise_plugin_shutdown(&api);
    CHECK(f.removed == 3);
    api.register_key = nullptr;
    CHECK(vise_plugin_init(&api, &info) == VISE_ERR_NOT_SUPPORTED);
    CHECK(f.removed == 5);
}
} // namespace

int main(int argc, char** argv) try
{
    CHECK(argc == 2);
    catalogTests(argv[1]);
    argumentTests();
    variableTests(argv[1]);
    bufferTests();
    pluginTests();
    std::cout << "Console tests passed\n";
    return 0;
} catch (const std::exception& e) {
    std::cerr << e.what() << '\n';
    return 1;
}
