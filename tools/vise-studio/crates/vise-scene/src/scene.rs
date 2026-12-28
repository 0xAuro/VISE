//! Flat scene of [`SceneNodeDto`] records. Index 0 is the root.
//! Parent links, visibility, kind, and LOD live beside the DTO because the wire
//! type has no fields for them. Child lists on the DTO stay empty.

use vise_studio_api::{EntityDefDto, SceneNodeDto, TransformDto};

use crate::transform::{self, ray_aabb, trs_to_matrix, Mat4};

pub const ROOT_NAME: &str = "root";

/// Local half-extent of a pickable node before its TRS. A unit cube at the origin.
pub const DEFAULT_HALF_EXTENT: [f32; 3] = [0.5, 0.5, 0.5];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Root,
    Entity,
    Prop,
    Light,
    Camera,
    Bone,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SceneError {
    #[error("node `{0}` already exists")]
    Duplicate(String),
    #[error("node `{0}` not found")]
    Missing(String),
    #[error("root cannot be removed")]
    RootProtected,
}

#[derive(Debug, Clone)]
struct NodeMeta {
    kind: NodeKind,
    visible: bool,
    lod_policy: String,
    parent: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Scene {
    nodes: Vec<SceneNodeDto>,
    meta: Vec<NodeMeta>,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    pub fn new() -> Self {
        let mut scene = Self {
            nodes: Vec::new(),
            meta: Vec::new(),
        };
        scene
            .insert(
                ROOT_NAME.to_string(),
                NodeKind::Root,
                identity_transform(),
                None,
                None,
                "default",
                true,
            )
            .expect("root");
        scene
    }

    pub fn nodes(&self) -> &[SceneNodeDto] {
        &self.nodes
    }

    pub fn add_node(
        &mut self,
        kind: NodeKind,
        name: impl Into<String>,
        transform: TransformDto,
        parent: Option<&str>,
    ) -> Result<(), SceneError> {
        if kind == NodeKind::Root {
            return Err(SceneError::Duplicate(ROOT_NAME.into()));
        }
        let parent_name = parent.unwrap_or(ROOT_NAME).to_string();
        self.index_of(&parent_name)?;
        self.insert(
            name.into(),
            kind,
            transform,
            Some(parent_name),
            None,
            "default",
            true,
        )
    }

    pub fn remove_node(&mut self, name: &str) -> Result<(), SceneError> {
        if name == ROOT_NAME {
            return Err(SceneError::RootProtected);
        }
        self.index_of(name)?;
        let drop_names = self.descendants_inclusive(name);
        let mut kept_nodes = Vec::new();
        let mut kept_meta = Vec::new();
        for (node, meta) in self.nodes.drain(..).zip(self.meta.drain(..)) {
            if drop_names.iter().any(|d| d == &node.name) {
                continue;
            }
            kept_nodes.push(node);
            kept_meta.push(meta);
        }
        self.nodes = kept_nodes;
        self.meta = kept_meta;
        Ok(())
    }

    pub fn get_node(&self, name: &str) -> Option<&SceneNodeDto> {
        self.index_of(name).ok().map(|i| &self.nodes[i])
    }

    pub fn kind_of(&self, name: &str) -> Option<NodeKind> {
        self.index_of(name).ok().map(|i| self.meta[i].kind)
    }

    pub fn set_transform(&mut self, name: &str, transform: TransformDto) -> Result<(), SceneError> {
        let i = self.index_of(name)?;
        self.nodes[i].transform = transform;
        Ok(())
    }

    pub fn set_visible(&mut self, name: &str, visible: bool) -> Result<(), SceneError> {
        let i = self.index_of(name)?;
        self.meta[i].visible = visible;
        Ok(())
    }

    pub fn is_visible(&self, name: &str) -> Option<bool> {
        self.index_of(name).ok().map(|i| self.meta[i].visible)
    }

    pub fn set_lod_policy(&mut self, name: &str, policy: impl Into<String>) -> Result<(), SceneError> {
        let i = self.index_of(name)?;
        self.meta[i].lod_policy = policy.into();
        Ok(())
    }

    pub fn lod_policy(&self, name: &str) -> Option<&str> {
        self.index_of(name).ok().map(|i| self.meta[i].lod_policy.as_str())
    }

    /// Replace the scene with a root plus one entity node per `CEntityDef` record.
    /// The node keeps the entity name, Z-up TRS, archetype, flags, and LOD parent.
    pub fn load_from_entities(&mut self, entities: &[EntityDefDto]) {
        self.nodes.clear();
        self.meta.clear();
        self.insert(
            ROOT_NAME.to_string(),
            NodeKind::Root,
            identity_transform(),
            None,
            None,
            "default",
            true,
        )
        .expect("root");
        for (index, entity) in entities.iter().enumerate() {
            let name = unique_name(&self.nodes, &entity.name, index);
            let lod = entity.lod.clone().unwrap_or_else(|| "none".into());
            self.insert(
                name,
                NodeKind::Entity,
                entity.transform.clone(),
                Some(ROOT_NAME.into()),
                Some(entity.clone()),
                &lod,
                true,
            )
            .expect("unique name");
        }
    }

    /// Closest visible node whose world AABB the ray enters. The root is not pickable.
    pub fn pick_ray(&self, origin: [f32; 3], dir: [f32; 3]) -> Option<String> {
        let mut best: Option<(f32, String)> = None;
        for (i, node) in self.nodes.iter().enumerate() {
            if self.meta[i].kind == NodeKind::Root || !self.meta[i].visible {
                continue;
            }
            let world = self.world_matrix(i);
            let (aabb_min, aabb_max) = aabb_from_matrix(&world, DEFAULT_HALF_EXTENT);
            if let Some(t) = ray_aabb(origin, dir, aabb_min, aabb_max) {
                let replace = match best.as_ref() {
                    None => true,
                    Some((best_t, _)) => t < *best_t,
                };
                if replace {
                    best = Some((t, node.name.clone()));
                }
            }
        }
        best.map(|(_, name)| name)
    }

    /// Union of visible, non-root world AABBs. Used to frame the view (`F`).
    pub fn scene_bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut any = false;
        for (i, _) in self.nodes.iter().enumerate() {
            if self.meta[i].kind == NodeKind::Root || !self.meta[i].visible {
                continue;
            }
            let world = self.world_matrix(i);
            let (a, b) = aabb_from_matrix(&world, DEFAULT_HALF_EXTENT);
            any = true;
            for axis in 0..3 {
                min[axis] = min[axis].min(a[axis]);
                max[axis] = max[axis].max(b[axis]);
            }
        }
        if any {
            (min, max)
        } else {
            ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
        }
    }

    fn insert(
        &mut self,
        name: String,
        kind: NodeKind,
        transform: TransformDto,
        parent: Option<String>,
        entity: Option<EntityDefDto>,
        lod_policy: &str,
        visible: bool,
    ) -> Result<(), SceneError> {
        if self.nodes.iter().any(|n| n.name == name) {
            return Err(SceneError::Duplicate(name));
        }
        self.nodes.push(SceneNodeDto {
            name,
            transform,
            entity,
            children: Vec::new(),
        });
        self.meta.push(NodeMeta {
            kind,
            visible,
            lod_policy: lod_policy.to_string(),
            parent,
        });
        Ok(())
    }

    fn index_of(&self, name: &str) -> Result<usize, SceneError> {
        self.nodes
            .iter()
            .position(|n| n.name == name)
            .ok_or_else(|| SceneError::Missing(name.to_string()))
    }

    fn descendants_inclusive(&self, name: &str) -> Vec<String> {
        let mut out = vec![name.to_string()];
        let mut i = 0;
        while i < out.len() {
            let parent = out[i].clone();
            for (idx, meta) in self.meta.iter().enumerate() {
                if meta.parent.as_deref() == Some(parent.as_str()) {
                    out.push(self.nodes[idx].name.clone());
                }
            }
            i += 1;
        }
        out
    }

    fn world_matrix(&self, index: usize) -> Mat4 {
        let mut chain = Vec::new();
        let mut cursor = Some(index);
        while let Some(i) = cursor {
            chain.push(i);
            cursor = self.meta[i]
                .parent
                .as_deref()
                .and_then(|name| self.nodes.iter().position(|n| n.name == name));
        }
        let mut world = transform::identity();
        for i in chain.into_iter().rev() {
            let local = trs_to_matrix(&self.nodes[i].transform);
            world = transform::mul_mat(&world, &local);
        }
        world
    }
}

fn identity_transform() -> TransformDto {
    TransformDto {
        translation: [0.0, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
    }
}

fn unique_name(nodes: &[SceneNodeDto], base: &str, index: usize) -> String {
    if !nodes.iter().any(|n| n.name == base) {
        return base.to_string();
    }
    let candidate = format!("{base}_{index}");
    if !nodes.iter().any(|n| n.name == candidate) {
        candidate
    } else {
        format!("{base}_{index}_dup")
    }
}

fn aabb_from_matrix(world: &Mat4, half: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for z in [-1.0_f32, 1.0] {
        for y in [-1.0_f32, 1.0] {
            for x in [-1.0_f32, 1.0] {
                let p = transform::transform_point(world, [x * half[0], y * half[1], z * half[2]]);
                for axis in 0..3 {
                    min[axis] = min[axis].min(p[axis]);
                    max[axis] = max[axis].max(p[axis]);
                }
            }
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32, z: f32) -> TransformDto {
        TransformDto {
            translation: [x, y, z],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }
    }

    fn entity(name: &str, x: f32, lod: i16) -> EntityDefDto {
        EntityDefDto {
            name: name.into(),
            archetype: "0x615B233D".into(),
            transform: at(x, 2.0, 3.0),
            lod: Some(lod.to_string()),
            flags: 0x11,
        }
    }

    #[test]
    fn load_entities_builds_z_up_nodes() {
        let entities = vec![entity("0xF7FE3C8F0050D615", -6414.08, 24), entity("prop_b", 10.0, -1)];
        let mut scene = Scene::new();
        scene.load_from_entities(&entities);
        assert_eq!(scene.nodes().len(), 3);
        assert_eq!(scene.kind_of(ROOT_NAME), Some(NodeKind::Root));
        let node = scene.get_node("0xF7FE3C8F0050D615").unwrap();
        assert!((node.transform.translation[0] + 6414.08).abs() < 1.0e-3);
        assert_eq!(node.transform.translation[2], 3.0);
        assert_eq!(node.entity.as_ref().unwrap().archetype, "0x615B233D");
        assert_eq!(node.entity.as_ref().unwrap().flags, 0x11);
        assert_eq!(scene.kind_of("0xF7FE3C8F0050D615"), Some(NodeKind::Entity));
        assert_eq!(scene.lod_policy("0xF7FE3C8F0050D615"), Some("24"));
        assert_eq!(scene.lod_policy("prop_b"), Some("-1"));
        let (min, max) = scene.scene_bounds();
        assert!(min[0] < -6414.0);
        assert!(max[0] > 10.0);
        assert!(max[2] > min[2]);
    }

    #[test]
    fn pick_orders_closest_and_skips_hidden() {
        let mut scene = Scene::new();
        scene
            .add_node(NodeKind::Prop, "far", at(5.0, 0.0, 0.0), None)
            .unwrap();
        scene
            .add_node(NodeKind::Prop, "near", at(0.0, 0.0, 0.0), None)
            .unwrap();
        scene
            .add_node(NodeKind::Light, "miss", at(0.0, 8.0, 0.0), Some("near"))
            .unwrap();
        let origin = [-10.0, 0.0, 0.0];
        let dir = [1.0, 0.0, 0.0];
        assert_eq!(scene.pick_ray(origin, dir).as_deref(), Some("near"));
        scene.set_visible("near", false).unwrap();
        assert_eq!(scene.is_visible("near"), Some(false));
        assert_eq!(scene.pick_ray(origin, dir).as_deref(), Some("far"));
        assert!(scene.pick_ray([-10.0, 4.0, 0.0], [0.0, 1.0, 0.0]).is_none());
        scene.set_visible("near", true).unwrap();
        scene.set_lod_policy("far", "lod-high").unwrap();
        assert_eq!(scene.lod_policy("far"), Some("lod-high"));
    }

    #[test]
    fn remove_drops_children_and_guards_root() {
        let mut scene = Scene::new();
        scene
            .add_node(NodeKind::Camera, "cam", at(0.0, -2.0, 1.5), None)
            .unwrap();
        scene
            .add_node(NodeKind::Bone, "bone", at(0.0, 0.0, 1.0), Some("cam"))
            .unwrap();
        assert!(scene.remove_node(ROOT_NAME).is_err());
        scene.remove_node("cam").unwrap();
        assert!(scene.get_node("cam").is_none());
        assert!(scene.get_node("bone").is_none());
        assert!(scene.get_node(ROOT_NAME).is_some());
        scene.set_transform(ROOT_NAME, at(1.0, 0.0, 0.0)).unwrap();
        assert_eq!(scene.get_node(ROOT_NAME).unwrap().transform.translation[0], 1.0);
        assert_eq!(scene.scene_bounds(), ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    }
}
