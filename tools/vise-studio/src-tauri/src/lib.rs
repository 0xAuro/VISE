//! VISE Studio desktop shell.

mod commands;
mod state;
mod v3;
mod v4;

pub use commands::run_self_test;
pub use state::{APP_NAME, APP_VERSION, GAME_BUILD};

pub fn run() {
    let studio = state::StudioState::new();
    let _retained = studio.retained();
    tauri::Builder::default()
        .manage(studio)
        .manage(state::TtpfCache::new())
        .invoke_handler(tauri::generate_handler![
            commands::studio_bootstrap,
            commands::browse_directory,
            commands::pick_folder,
            commands::pick_file,
            commands::inspect_asset,
            commands::read_file_hex,
            commands::open_ttpf_pool,
            commands::list_ttpf_entries,
            commands::decode_ttpf_entry_vimg1,
            commands::load_image_vimg1,
            commands::export_ttpf_png,
            commands::encode_dgtex_file,
            commands::load_mesh_vmesh1,
            commands::export_mesh_glb,
            commands::reveal_in_explorer,
            commands::hash_lookup,
            commands::devbridge_ping,
            commands::devbridge_reload,
            commands::set_game_folder,
            v3::studio_rpf_tree,
            v3::studio_extract_rpf_entry,
            v3::studio_index_models,
            v3::studio_load_rpf_model_vmesh1,
            v3::studio_inspect_rpf_model,
            v4::studio_load_model_texture_vimg1,
            v4::studio_parse_zmap_entities,
            v3::studio_export_rpf_model_glb,
            v3::studio_list_ztd_textures,
            v3::studio_decode_ztd_texture_vimg1,
            v3::studio_export_ztd_png,
            v3::studio_read_rpf_xml,
            v3::studio_stage_texture_replace,
            v3::studio_stage_model_replace,
            v3::studio_stage_xml_edit,
            v3::studio_list_staged,
            v3::studio_remove_staged,
            v3::studio_clear_staged,
            v3::studio_install_staged,
            v3::studio_export_staged_zip,
            v3::list_runner_mods,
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
