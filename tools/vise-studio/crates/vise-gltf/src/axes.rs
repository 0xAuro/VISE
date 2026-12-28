//! Z-up (VISE / RAGE, metres) <-> Y-up (glTF 2.0) with right-handed winding.
//!
//! `z_up_to_y_up([x, y, z]) = [x, z, -y]`
//! `y_up_to_z_up([x, y, z]) = [x, -z, y]`
//!
//! Negation is exact on finite `f32`, so a round trip restores the original bits.

/// VISE Z-up position or normal into glTF Y-up.
pub fn z_up_to_y_up(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[2], -v[1]]
}

/// glTF Y-up position or normal into VISE Z-up.
pub fn y_up_to_z_up(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[2], v[1]]
}

/// Component-wise bounds. An empty list is a zero box.
pub fn aabb_of(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let Some(first) = positions.first().copied() else {
        return ([0.0; 3], [0.0; 3]);
    };
    let mut min = first;
    let mut max = first;
    for p in positions.iter().skip(1) {
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_conversion_is_involutive_and_matches_the_spec_map() {
        let samples = [
            [0.0, 0.0, 0.0],
            [1.0, 2.0, 3.0],
            [-0.9, -2.2, 0.25],
            [0.75, 1.3, 1.55],
            [f32::from_bits(0x8000_0000), 4.5, -0.125],
        ];
        for p in samples {
            assert_eq!(z_up_to_y_up(p), [p[0], p[2], -p[1]]);
            assert_eq!(y_up_to_z_up(p), [p[0], -p[2], p[1]]);
            assert_eq!(y_up_to_z_up(z_up_to_y_up(p)), p);
            assert_eq!(z_up_to_y_up(y_up_to_z_up(p)), p);
        }
    }

    #[test]
    fn triangle_winding_stays_right_handed() {
        // XY triangle in Z-up has normal +Z. After the map it must face +Y.
        let a = z_up_to_y_up([0.0, 0.0, 0.0]);
        let b = z_up_to_y_up([1.0, 0.0, 0.0]);
        let c = z_up_to_y_up([0.0, 1.0, 0.0]);
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        assert!(n[1] > 0.0, "converted normal should point +Y, got {n:?}");
        assert_eq!(n[0], 0.0);
        assert_eq!(n[2], 0.0);
    }

    #[test]
    fn aabb_tracks_converted_positions() {
        let z = [[-0.9, -2.2, 0.25], [0.9, 2.2, 1.55]];
        let y: Vec<[f32; 3]> = z.into_iter().map(z_up_to_y_up).collect();
        let (min, max) = aabb_of(&y);
        assert_eq!(min, [-0.9, 0.25, -2.2]);
        assert_eq!(max, [0.9, 1.55, 2.2]);
        let back: Vec<[f32; 3]> = y.into_iter().map(y_up_to_z_up).collect();
        assert_eq!(aabb_of(&back), ([-0.9, -2.2, 0.25], [0.9, 2.2, 1.55]));
        assert_eq!(aabb_of(&[]), ([0.0; 3], [0.0; 3]));
    }
}
