#include "trainer.hpp"
#include "menu_rows.hpp"

#include <vise_story.hpp>

namespace vise_menu {

void Trainer::add_story_flow_catalog_rows(MenuPage& page) {
    page.rows.push_back(make_section("STORY FLOW (1.0.2.1)"));
    auto all = make_submenu("Search All Flow Nodes", "Search by title, chapter, category, ID or hash.", "story_flow_all");
    all.right_text = std::to_string(vise::story::missions.size());
    page.rows.push_back(std::move(all));
    for (int chapter = 1; chapter <= 5; ++chapter) {
        const auto label = std::to_string(chapter);
        page.rows.push_back(make_submenu("Chapter " + label, "Browse story flow nodes by category.",
                                        "story_flow_chapter_" + label));
    }
}

MenuPage Trainer::build_story_flow_page(int chapter) {
    MenuPage page{};
    page.id = chapter ? "story_flow_chapter_" + std::to_string(chapter) : "story_flow_all";
    page.subtitle = chapter ? "STORY FLOW / CHAPTER " + std::to_string(chapter) : "STORY FLOW / ALL CHAPTERS";
    page.searchable = true;

    constexpr std::array categories{
        vise::story::Category::Story, vise::story::Category::Contact,
        vise::story::Category::Character, vise::story::Category::Task,
    };
    for (int current = 1; current <= 5; ++current) {
        if (chapter && current != chapter)
            continue;
        for (const auto category : categories) {
            const std::string group = "Chapter " + std::to_string(current) + " / " +
                                      vise::story::category_name(category);
            const auto group_start = page.rows.size();
            for (std::size_t i = 0; i < vise::story::missions.size(); ++i) {
                const auto& mission = vise::story::missions[i];
                if (mission.chapter != current || mission.category != category)
                    continue;
                if (page.rows.size() == group_start)
                    page.rows.push_back(make_section(group));
                const auto hash = format_hash32(mission.node);
                const std::string title = mission.title[0] ? mission.title : "Flow node " + hash;
                const std::string description = group + " | " + hash +
                    (mission.id[0] ? std::string(" | ") + mission.id : "");
                auto row = make_submenu(title, description, "story_flow_node_" + std::to_string(i));
                if (mission.self_start)
                    row.right_text = "AUTO-START";
                page.rows.push_back(std::move(row));
            }
        }
    }
    return page;
}

MenuPage Trainer::build_story_flow_detail(std::size_t index) {
    MenuPage page{};
    page.id = "story_flow_node_" + std::to_string(index);
    if (index >= vise::story::missions.size())
        return page;
    const auto& mission = vise::story::missions[index];
    const auto hash = format_hash32(mission.node);
    page.subtitle = mission.title[0] ? mission.title : "FLOW NODE " + hash;
    page.rows.push_back(make_section("CHAPTER " + std::to_string(mission.chapter) + " / " +
                                    vise::story::category_name(mission.category)));

    page.rows.push_back(make_action(
        "Run Story Flow",
        "Advances the current story to this node. Use a separate save slot. " +
            std::string(mission.self_start ? "This node can start on its own." : "Follow the game's mission prompt."),
        [this, node = mission.node]() {
            enqueue([this, node]() {
                if (save_protection_.disguised()) {
                    notify("Restore the original protagonist before running Story Flow");
                    return;
                }
                vise::NativeCall mission_active{};
                const bool readable = inv_.call_raw(vise::story::mission_active_hash, mission_active);
                if (!readable) {
                    notify("Story Flow is unavailable in this session");
                    return;
                }
                double cooldown = 0.0;
                {
                    std::lock_guard lock(state_mutex_);
                    cooldown = mission_teardown_cooldown_sec_;
                }
                if (mission_active.return_bool() || cooldown > 0.0 ||
                    !missions::scan_active_mission_threads(inv_).empty() ||
                    mission_stream_.phase != missions::MissionStreamPhase::Idle) {
                    notify("Story Flow requires free roam and a settled mission teardown");
                    return;
                }
                vise::NativeCall call{};
                call.push_u32(node);
                if (!inv_.call_raw(vise::story::flow_run_hash, call)) {
                    notify("Story Flow is unavailable in this session");
                } else if (!call.return_bool()) {
                    notify("Story Flow blocked by an active mission, flow request or teardown");
                } else {
                    watched_story_node_ = node;
                    notify("Story Flow queued for " + format_hash32(node));
                }
            });
        }, hash));
    return page;
}

bool Trainer::story_flow_pending() const {
    vise::NativeCall call{};
    if (!inv_.call_raw(vise::story::flow_status_hash, call))
        return false;
    const auto status = static_cast<vise::story::FlowStatus>(call.return_i32(1));
    return status == vise::story::FlowStatus::queued || status == vise::story::FlowStatus::running;
}

void Trainer::advance_story_flow_status() {
    if (!watched_story_node_)
        return;
    vise::NativeCall call{};
    if (!inv_.call_raw(vise::story::flow_status_hash, call))
        return;
    const auto status = static_cast<vise::story::FlowStatus>(call.return_i32(1));
    if (call.return_u64() == watched_story_node_ &&
        (status == vise::story::FlowStatus::queued || status == vise::story::FlowStatus::running))
        return;
    if (call.return_u64() == watched_story_node_) {
        notify(std::string("Story Flow ") + vise::story::status_name(status) + " for " +
               format_hash32(watched_story_node_));
    }
    watched_story_node_ = 0;
}

} // namespace vise_menu
