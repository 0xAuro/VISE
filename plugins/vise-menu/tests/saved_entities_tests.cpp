#include "garage_store.hpp"
#include "prop_sets.hpp"
#include "weapon_catalog.hpp"

#include <chrono>
#include <cstdio>
#include <iterator>
#include <numbers>
#include <set>

namespace {

using namespace vise_menu;
namespace fs = std::filesystem;

int failures = 0;

void check(bool condition, const char* expression, int line) {
    if (!condition) {
        std::fprintf(stderr, "saved_entities_tests.cpp:%d: %s\n", line, expression);
        ++failures;
    }
}

#define CHECK(expr) check(static_cast<bool>(expr), #expr, __LINE__)

class TempDirectory {
public:
    TempDirectory() : path(fs::temp_directory_path() / ("vise-menu-saved-entities-" +
        std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()))) {
        fs::create_directory(path);
    }

    ~TempDirectory() {
        std::error_code ec;
        fs::remove_all(path, ec);
    }

    const fs::path path;
};

std::string read_file(const fs::path& path) {
    std::ifstream in(path, std::ios::binary);
    return {std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>()};
}

void write_file(const fs::path& path, std::string_view text) {
    std::ofstream out(path, std::ios::binary | std::ios::trunc);
    out << text;
    CHECK(out.good());
}

void test_garage() {
    TempDirectory temp;
    const auto path = temp.path / "vise-menu-garage.json";
    GarageStore store;
    CHECK(store.load(temp.path));
    CHECK(store.entries().empty());

    GarageVehicle car;
    car.name = "  Lucia's \"Night\\Shift\"  ";
    car.model_hash = 0xFFEEDDCCBBAA9988ull;
    car.model_name = "comet";
    car.primary_paint = 0xFFFFFFFFu;
    car.secondary_paint = 2;
    car.pearlescent_paint = 3;
    car.tertiary_paint = 4;
    car.plate_text = "LUC 421";
    car.plate_type = 2;
    car.plate_style = 5;
    car.mods = {car.primary_paint, 2, 3, 4, 5, 6, 7};
    car.lights = {{0xC6A2C4F2u, true}, {0x3EDD8F5Cu, false}};
    car.handling = {true, 2.7f, 19.125f, 1.84f, -0.75f, -82, -71, -4.25f, 3.25f, 37, 23};
    car.dirt = 0.12345678f;
    car.interior_dirt = 0.54f;
    car.engine_health = 0.77f;
    car.body_health = 0.5f;
    car.tank_health = 0.92f;
    CHECK(store.put(car));
    CHECK(fs::is_regular_file(path));
    CHECK(std::distance(fs::directory_iterator(temp.path), fs::directory_iterator{}) == 1);

    GarageStore loaded;
    CHECK(loaded.load(temp.path));
    CHECK(loaded.entries().size() == 1);
    if (loaded.entries().empty()) return;
    const auto saved = loaded.entries().front();
    CHECK(saved.name == "Lucia's \"Night\\Shift\"");
    CHECK(saved.model_name == car.model_name && saved.model_hash == car.model_hash);
    CHECK(saved.primary_paint == car.primary_paint && saved.secondary_paint == car.secondary_paint);
    CHECK(saved.pearlescent_paint == car.pearlescent_paint && saved.tertiary_paint == car.tertiary_paint);
    CHECK(saved.plate_text == car.plate_text && saved.plate_type == car.plate_type && saved.plate_style == car.plate_style);
    CHECK(saved.mods == car.mods);
    CHECK(saved.lights.size() == 2 && saved.lights.front().group == car.lights.front().group &&
          saved.lights.front().on && !saved.lights.back().on);
    CHECK(saved.dirt == car.dirt && saved.interior_dirt == car.interior_dirt);
    CHECK(saved.engine_health == car.engine_health && saved.body_health == car.body_health && saved.tank_health == car.tank_health);
    const auto& t = saved.handling;
    CHECK(t.drift_mode && t.power_mult == car.handling.power_mult && t.top_speed_boost_pct == car.handling.top_speed_boost_pct);
    CHECK(t.brake_strength == car.handling.brake_strength && t.brake_bias == car.handling.brake_bias);
    CHECK(t.front_height_mm == -82 && t.rear_height_mm == -71 && t.front_camber_deg == -4.25f && t.rear_camber_deg == 3.25f);
    CHECK(t.front_track_mm == 37 && t.rear_track_mm == 23);

    const auto pristine = read_file(path);
    car.name = "LUCIA'S \"NIGHT\\SHIFT\"";
    CHECK(!loaded.put(car));
    CHECK(read_file(path) == pristine);
    car.dirt = 0.4f;
    CHECK(loaded.put(car, true));
    CHECK(loaded.entries().front().name == saved.name);
    CHECK(loaded.entries().front().dirt == 0.4f);
    auto other = car;
    other.name = "Another Car";
    CHECK(loaded.put(other));
    CHECK(!loaded.rename(saved.name, "another car"));
    CHECK(loaded.rename(saved.name, "Vice Sunset"));
    CHECK(loaded.erase("ANOTHER CAR"));
    CHECK(!loaded.erase("missing"));
    CHECK(store.load(temp.path) && store.entries().size() == 1 && store.entries().front().name == "Vice Sunset");

    const auto current = read_file(path);
    const auto backup = temp.path / "backup.json";
    fs::rename(path, backup);
    fs::create_directory(path);
    CHECK(!store.rename("Vice Sunset", "Blocked"));
    CHECK(store.entries().front().name == "Vice Sunset");
    fs::remove(path);
    fs::rename(backup, path);
    CHECK(read_file(path) == current);

    const std::string_view bad_json[] = {
        "{\"version\":1,\"vehicles\":[", "{\"version\":1,\"vehicles\":[{}]}",
        "{\"version\":1,\"vehicles\":[],}", "{\"version\":1,\"vehicles\":[]} garbage",
        "{\"version\":1,\"version\":1,\"vehicles\":[]}", "{\"version\":2,\"vehicles\":[]}",
        "{\"version\":01,\"vehicles\":[]}", "{\"version\":1,\"vehicles\":[{\"name\":\"bad\\q\"}]}"
    };
    for (const auto raw : bad_json) {
        write_file(path, raw);
        CHECK(!store.load(temp.path));
        CHECK(store.entries().size() == 1 && store.entries().front().name == "Vice Sunset");
        CHECK(!store.put(other));
        CHECK(read_file(path) == raw);
    }
    write_file(path, std::string(saved_entities::kMaxFileBytes + 1, ' '));
    CHECK(!store.load(temp.path));
    write_file(path, current);
    CHECK(store.load(temp.path));
    CHECK(store.erase("Vice Sunset"));
    CHECK(loaded.load(temp.path) && loaded.entries().empty());
}

bool approx(float a, float b) { return std::abs(a - b) < 0.0001f; }

void test_prop_sets() {
    TempDirectory temp;
    const auto path = temp.path / "vise-menu-propsets.json";
    PropSetStore store;
    CHECK(store.load(temp.path));
    PropSet set;
    set.name = "Docks \"Night Layout\"";
    set.anchor = {100, 200, 30};
    set.heading = std::numbers::pi_v<float> / 2;
    set.props = {
        {0xFFFFFFFFFFFFFFFFull, "prop_cone", {102, 202, 33}, {0.5f, -0.25f, 0.3f}, true, false, false},
        {0x9987550000000001ull, "prop_chair", {99, 197, 29}, {-0.4f, 0.9f, -0.2f}, false, true, true},
    };
    CHECK(store.put(set));
    CHECK(!store.put(set));
    PropSetStore loaded;
    CHECK(loaded.load(temp.path));
    CHECK(loaded.entries().size() == 1);
    if (loaded.entries().empty()) return;
    const auto& original = loaded.entries().front();
    CHECK(original.name == set.name && original.heading == set.heading);
    CHECK(original.anchor.x == 100 && original.anchor.y == 200 && original.anchor.z == 30);
    CHECK(original.props.size() == 2);
    if (original.props.size() != 2) return;
    for (std::size_t i = 0; i < set.props.size(); ++i) {
        const auto& want = set.props[i];
        const auto& got = original.props[i];
        CHECK(got.model_hash == want.model_hash && got.model_name == want.model_name);
        CHECK(got.position.x == want.position.x && got.position.y == want.position.y && got.position.z == want.position.z);
        CHECK(got.rotation.x == want.rotation.x && got.rotation.y == want.rotation.y && got.rotation.z == want.rotation.z);
        CHECK(got.frozen == want.frozen && got.dynamic == want.dynamic && got.collision == want.collision);
    }

    const auto first = relative_prop_placement(original.props[0], original, {10, 20, 1}, 0.0f);
    const auto second = relative_prop_placement(original.props[1], original, {10, 20, 1}, 0.0f);
    CHECK(approx(first.position.x, 12) && approx(first.position.y, 18) && approx(first.position.z, 4));
    CHECK(approx(second.position.x, 7) && approx(second.position.y, 21) && approx(second.position.z, 0));
    CHECK(first.rotation.x == 0.5f && first.rotation.y == -0.25f);
    CHECK(approx(first.rotation.z, 0.3f - set.heading));
    CHECK(first.frozen && !first.dynamic && !first.collision && first.model_hash == set.props[0].model_hash);

    const auto pristine = read_file(path);
    auto invalid = set;
    invalid.name = "Invalid";
    invalid.props.front().rotation.z = std::numeric_limits<float>::infinity();
    CHECK(!loaded.put(invalid));
    CHECK(read_file(path) == pristine);
    write_file(path, pristine.substr(0, pristine.size() / 2));
    CHECK(!loaded.load(temp.path));
    CHECK(!loaded.erase(set.name));
    CHECK(loaded.entries().size() == 1);
    write_file(path, pristine);
    CHECK(loaded.load(temp.path));
    CHECK(loaded.erase(set.name));
    CHECK(store.load(temp.path) && store.entries().empty());
}

void test_weapon_catalog() {
    CHECK(kWeaponCatalog.size() >= 117);
    std::set<uint32_t> hashes;
    std::set<std::string_view> categories;
    for (const auto& category : kWeaponCategories) {
        CHECK(categories.insert(category.id).second);
        CHECK(weapon_count_in_category(category.id) > 0);
    }
    for (const auto& entry : kWeaponCatalog) {
        CHECK(entry.key != 0 && hashes.insert(entry.key).second);
        CHECK(!std::string_view(entry.display).empty() && entry.default_ammo > 0);
        CHECK(categories.contains(entry.category));
    }
    for (const auto key : {0x7F0243FEu, 0xE33BF980u, 0xA13BCF8Eu, 0x5DDF8E20u, 0x3BB4EDF6u,
                           0x573FE73Au, 0x2ADA4BA0u, 0x57DF654Fu, 0xCD41EFD4u, 0xA120AF7Bu, 0x535741A4u}) {
        CHECK(hashes.contains(key));
    }
}

} // namespace

int main(int argc, char** argv) {
    if (argc != 2) return 2;
    const std::string_view test = argv[1];
    if (test == "garage") test_garage();
    else if (test == "prop_sets") test_prop_sets();
    else if (test == "weapon_catalog") test_weapon_catalog();
    else return 2;
    return failures == 0 ? 0 : 1;
}
