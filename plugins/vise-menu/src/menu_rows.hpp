#pragma once

#include "menu_ui.hpp"

namespace vise_menu {

inline MenuRow make_action(std::string label, std::string desc, std::function<void()> fn, std::string right_text = {}) {
    MenuRow r{};
    r.kind = RowKind::Action;
    r.label = std::move(label);
    r.description = std::move(desc);
    r.right_text = std::move(right_text);
    r.on_activate = std::move(fn);
    return r;
}


inline MenuRow make_submenu(std::string label, std::string desc, std::string target) {
    MenuRow r{};
    r.kind = RowKind::Submenu;
    r.label = std::move(label);
    r.description = std::move(desc);
    r.target_menu = std::move(target);
    return r;
}


inline MenuRow make_toggle(std::string label, std::string desc, bool val, std::function<void(bool)> fn) {
    MenuRow r{};
    r.kind = RowKind::Toggle;
    r.label = std::move(label);
    r.description = std::move(desc);
    r.bool_val = val;
    r.on_toggle = std::move(fn);
    return r;
}


inline MenuRow make_section(std::string label) {
    MenuRow r{};
    r.kind = RowKind::SectionHeader;
    r.label = std::move(label);
    return r;
}


} // namespace vise_menu
