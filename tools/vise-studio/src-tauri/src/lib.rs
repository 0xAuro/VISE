//! VISE Studio desktop shell.

mod commands;
mod state;

pub use commands::run_self_test;
pub use state::{APP_NAME, APP_VERSION, GAME_BUILD};

pub fn run() {
    tauri::Builder::default()
        .manage(state::StudioState::new())
        .invoke_handler(tauri::generate_handler![
            commands::studio_bootstrap,
            commands::detect_runners_cmd,
            commands::browse_folder,
            commands::pick_folder,
            commands::inspect_asset,
            commands::load_mesh_vmesh1,
            commands::load_texture_vimg1,
            commands::encode_dgtex,
            commands::export_glb_cmd,
            commands::import_glb_cmd,
            commands::diff_vpatch,
            commands::export_timecycle,
            commands::export_weapon_tuning,
            commands::package_mod,
            commands::push_live,
            commands::devbridge_health,
            commands::devbridge_reload,
            commands::devbridge_eval,
            commands::devbridge_perf,
            commands::devbridge_screenshot,
            commands::send_fk_pose,
            commands::poll_blender_bridge_cmd,
            commands::hash_lookup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running VISE Studio");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_is_clean() {
        let report = run_self_test().expect("self-test");
        assert!(report.contains("self-test OK"), "{report}");
        assert!(report.contains("VMESH1"));
        assert!(report.contains("VIMG1"));
        assert!(report.contains("RPF9"));
        assert!(report.contains("RSC8"));
        assert!(report.contains("vise.mod.json"));
    }

    #[test]
    fn version_string() {
        assert_eq!(APP_VERSION, "0.1.0");
        assert_eq!(GAME_BUILD, "1.0.2.1");
        assert_eq!(APP_NAME, "VISE Studio");
    }
}
