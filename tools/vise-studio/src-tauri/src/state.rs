//! Process state shared by Tauri commands. Headless `--self-test` does not need it.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use vise_hash::NameDict;
use vise_project::StudioProject;
use vise_studio_api::{SceneNodeDto, StudioProjectDto};

pub const APP_NAME: &str = "VISE Studio";
pub const APP_VERSION: &str = "0.1.0";
pub const GAME_BUILD: &str = "1.0.2.1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevBridgeConfig {
    pub host: String,
    pub port: u16,
    pub token: Option<String>,
}

impl Default for DevBridgeConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 19660,
            token: None,
        }
    }
}

pub struct StudioState {
    pub project: Mutex<Option<StudioProject>>,
    pub project_hint: Mutex<StudioProjectDto>,
    pub scene: Mutex<SceneNodeDto>,
    pub runner: Mutex<Option<PathBuf>>,
    pub bridge: Mutex<DevBridgeConfig>,
    pub blender_sha: Mutex<Option<String>>,
    pub names: Mutex<NameDict>,
}

impl StudioState {
    pub fn new() -> Self {
        let mut names = NameDict::new();
        for name in [
            "calib_cube",
            "calib_pillar",
            "calib_vehicle_proxy",
            "prop_bench_01",
            "WEAPON_PISTOL",
            "sun_col_r",
        ] {
            names.insert_name(name);
        }
        Self {
            project: Mutex::new(None),
            project_hint: Mutex::new(StudioProjectDto {
                name: "Untitled".into(),
                root: String::new(),
                packages: Vec::new(),
                active_runner: None,
            }),
            scene: Mutex::new(demo_scene()),
            runner: Mutex::new(None),
            bridge: Mutex::new(DevBridgeConfig::default()),
            blender_sha: Mutex::new(None),
            names: Mutex::new(names),
        }
    }
}

impl Default for StudioState {
    fn default() -> Self {
        Self::new()
    }
}

fn demo_scene() -> SceneNodeDto {
    use vise_studio_api::TransformDto;
    SceneNodeDto {
        name: "root".into(),
        transform: TransformDto {
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        },
        entity: None,
        children: vec![SceneNodeDto {
            name: "calib_cube".into(),
            transform: TransformDto {
                translation: [0.0, 0.0, 0.5],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            },
            entity: None,
            children: Vec::new(),
        }],
    }
}

pub fn lock_err(err: impl std::fmt::Display) -> String {
    format!("state lock: {err}")
}
