//! Z-up, right-handed TRS. Matrices are column-major 4×4.
//!
//! Axes: +X right, +Y forward, +Z up. A positive rotation follows the right-hand rule.
//! Euler degrees are `[pitch, roll, yaw]` about X, Y, Z. The rotation is
//! `Rz(yaw) * Rx(pitch) * Ry(roll)`. A transform is `T * R * S`. Quaternions are xyzw.

use vise_studio_api::TransformDto;

/// Column-major 4×4.
pub type Mat4 = [f32; 16];

const EPS: f32 = 1.0e-6;

pub fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * std::f32::consts::PI / 180.0
}

pub fn radians_to_degrees(radians: f32) -> f32 {
    radians * 180.0 / std::f32::consts::PI
}

pub fn identity() -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

/// `[pitch, roll, yaw]` degrees → unit quaternion xyzw.
pub fn euler_deg_to_quat(pitch_roll_yaw_deg: [f32; 3]) -> [f32; 4] {
    let pitch = degrees_to_radians(pitch_roll_yaw_deg[0]);
    let roll = degrees_to_radians(pitch_roll_yaw_deg[1]);
    let yaw = degrees_to_radians(pitch_roll_yaw_deg[2]);
    let qy = quat_axis_angle([0.0, 1.0, 0.0], roll);
    let qx = quat_axis_angle([1.0, 0.0, 0.0], pitch);
    let qz = quat_axis_angle([0.0, 0.0, 1.0], yaw);
    normalize_quat(quat_mul(qz, quat_mul(qx, qy)))
}

/// Unit quaternion xyzw → `[pitch, roll, yaw]` degrees.
pub fn quat_to_euler_deg(quat_xyzw: [f32; 4]) -> [f32; 3] {
    let m = rotation_matrix(normalize_quat(quat_xyzw));
    let r01 = m[4];
    let r11 = m[5];
    let r10 = m[1];
    let r00 = m[0];
    let r20 = m[2];
    let r21 = m[6];
    let r22 = m[10];
    let pitch = r21.clamp(-1.0, 1.0).asin();
    let (roll, yaw) = if pitch.cos().abs() > 1.0e-4 {
        (f32::atan2(-r20, r22), f32::atan2(-r01, r11))
    } else {
        (0.0, f32::atan2(r10, r00))
    };
    [
        radians_to_degrees(pitch),
        radians_to_degrees(roll),
        radians_to_degrees(yaw),
    ]
}

pub fn trs_to_matrix(xf: &TransformDto) -> Mat4 {
    let t = translation_matrix(xf.translation);
    let r = rotation_matrix(normalize_quat(xf.rotation));
    let s = scale_matrix(xf.scale);
    mul_mat(&mul_mat(&t, &r), &s)
}

pub fn matrix_to_trs(m: &Mat4) -> TransformDto {
    let translation = [m[12], m[13], m[14]];
    let c0 = [m[0], m[1], m[2]];
    let c1 = [m[4], m[5], m[6]];
    let c2 = [m[8], m[9], m[10]];
    let mut sx = length(c0);
    let sy = length(c1);
    let sz = length(c2);
    let cross_xy = cross(c0, c1);
    if dot(cross_xy, c2) < 0.0 {
        sx = -sx;
    }
    let scale = [sx, sy, sz];
    let inv = |axis: [f32; 3], s: f32| {
        if s.abs() < EPS {
            [0.0, 0.0, 0.0]
        } else {
            [axis[0] / s, axis[1] / s, axis[2] / s]
        }
    };
    let mut rot = identity();
    let x = inv(c0, sx);
    let y = inv(c1, sy);
    let z = inv(c2, sz);
    rot[0] = x[0];
    rot[1] = x[1];
    rot[2] = x[2];
    rot[4] = y[0];
    rot[5] = y[1];
    rot[6] = y[2];
    rot[8] = z[0];
    rot[9] = z[1];
    rot[10] = z[2];
    TransformDto {
        translation,
        rotation: quat_from_rotation(&rot),
        scale,
    }
}

/// Inverse of a TRS written back as TRS. Scale must be uniform; a non-uniform
/// scale does not stay a `T * R * S` product after inversion. A zero scale becomes zero.
pub fn invert_trs(xf: &TransformDto) -> TransformDto {
    let s = xf.scale[0];
    let inv_s = invert_component(s);
    let q = normalize_quat(xf.rotation);
    let inv_q = [-q[0], -q[1], -q[2], q[3]];
    let rotated = rotate_vec(inv_q, xf.translation);
    TransformDto {
        translation: [-rotated[0] * inv_s, -rotated[1] * inv_s, -rotated[2] * inv_s],
        rotation: inv_q,
        scale: [inv_s, inv_s, inv_s],
    }
}

/// Gauss-Jordan inverse. Singular inputs return the identity.
pub fn invert_matrix(m: &Mat4) -> Mat4 {
    let mut a = *m;
    let mut inv = identity();
    for col in 0..4 {
        let mut pivot = col;
        let mut best = a[col * 4 + col].abs();
        for row in (col + 1)..4 {
            let v = a[col * 4 + row].abs();
            if v > best {
                best = v;
                pivot = row;
            }
        }
        if best < EPS {
            return identity();
        }
        if pivot != col {
            for k in 0..4 {
                a.swap(k * 4 + col, k * 4 + pivot);
                inv.swap(k * 4 + col, k * 4 + pivot);
            }
        }
        let diag = a[col * 4 + col];
        for k in 0..4 {
            a[k * 4 + col] /= diag;
            inv[k * 4 + col] /= diag;
        }
        for row in 0..4 {
            if row == col {
                continue;
            }
            let f = a[col * 4 + row];
            if f.abs() < EPS {
                continue;
            }
            for k in 0..4 {
                a[k * 4 + row] -= f * a[k * 4 + col];
                inv[k * 4 + row] -= f * inv[k * 4 + col];
            }
        }
    }
    inv
}

pub fn transform_point(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

/// Slab test. Returns the nearest non-negative hit distance along `dir` (not required to be unit).
/// A ray that starts inside the box hits at distance 0.
pub fn ray_aabb(origin: [f32; 3], dir: [f32; 3], aabb_min: [f32; 3], aabb_max: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0_f32;
    let mut tmax = f32::INFINITY;
    for axis in 0..3 {
        if dir[axis].abs() < EPS {
            if origin[axis] < aabb_min[axis] || origin[axis] > aabb_max[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / dir[axis];
        let mut t1 = (aabb_min[axis] - origin[axis]) * inv;
        let mut t2 = (aabb_max[axis] - origin[axis]) * inv;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        tmin = tmin.max(t1);
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    if tmax < 0.0 {
        return None;
    }
    if tmin >= 0.0 {
        Some(tmin)
    } else {
        Some(tmax)
    }
}

pub fn mul_mat(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut c = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            c[col * 4 + row] = sum;
        }
    }
    c
}

fn translation_matrix(t: [f32; 3]) -> Mat4 {
    let mut m = identity();
    m[12] = t[0];
    m[13] = t[1];
    m[14] = t[2];
    m
}

fn scale_matrix(s: [f32; 3]) -> Mat4 {
    let mut m = identity();
    m[0] = s[0];
    m[5] = s[1];
    m[10] = s[2];
    m
}

fn rotation_matrix(q: [f32; 4]) -> Mat4 {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

fn quat_from_rotation(m: &Mat4) -> [f32; 4] {
    let r00 = m[0];
    let r10 = m[1];
    let r20 = m[2];
    let r01 = m[4];
    let r11 = m[5];
    let r21 = m[6];
    let r02 = m[8];
    let r12 = m[9];
    let r22 = m[10];
    let trace = r00 + r11 + r22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (r21 - r12) / s,
            (r02 - r20) / s,
            (r10 - r01) / s,
            0.25 * s,
        ]
    } else if r00 > r11 && r00 > r22 {
        let s = (1.0 + r00 - r11 - r22).sqrt() * 2.0;
        [
            0.25 * s,
            (r01 + r10) / s,
            (r02 + r20) / s,
            (r21 - r12) / s,
        ]
    } else if r11 > r22 {
        let s = (1.0 + r11 - r00 - r22).sqrt() * 2.0;
        [
            (r01 + r10) / s,
            0.25 * s,
            (r12 + r21) / s,
            (r02 - r20) / s,
        ]
    } else {
        let s = (1.0 + r22 - r00 - r11).sqrt() * 2.0;
        [
            (r02 + r20) / s,
            (r12 + r21) / s,
            0.25 * s,
            (r10 - r01) / s,
        ]
    };
    let mut q = normalize_quat(q);
    if q[3] < 0.0 {
        q = [-q[0], -q[1], -q[2], -q[3]];
    }
    q
}

fn quat_axis_angle(axis: [f32; 3], radians: f32) -> [f32; 4] {
    let half = radians * 0.5;
    let s = half.sin();
    [axis[0] * s, axis[1] * s, axis[2] * s, half.cos()]
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x1, y1, z1, w1) = (a[0], a[1], a[2], a[3]);
    let (x2, y2, z2, w2) = (b[0], b[1], b[2], b[3]);
    [
        w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2,
        w1 * y2 - x1 * z2 + y1 * w2 + z1 * x2,
        w1 * z2 + x1 * y2 - y1 * x2 + z1 * w2,
        w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2,
    ]
}

fn rotate_vec(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let p = [v[0], v[1], v[2], 0.0];
    let inv = [-q[0], -q[1], -q[2], q[3]];
    let r = quat_mul(quat_mul(q, p), inv);
    [r[0], r[1], r[2]]
}

pub(crate) fn normalize_quat(q: [f32; 4]) -> [f32; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len < EPS {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    }
}

fn invert_component(s: f32) -> f32 {
    if s.abs() < EPS {
        0.0
    } else {
        1.0 / s
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1.0e-4, "{a} != {b}");
    }

    fn approx3(a: [f32; 3], b: [f32; 3]) {
        for i in 0..3 {
            approx(a[i], b[i]);
        }
    }

    fn xf(t: [f32; 3], r: [f32; 4], s: [f32; 3]) -> TransformDto {
        TransformDto {
            translation: t,
            rotation: r,
            scale: s,
        }
    }

    #[test]
    fn identity_trs_is_identity_matrix() {
        let m = trs_to_matrix(&xf([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]));
        assert_eq!(m, identity());
        let back = matrix_to_trs(&m);
        approx3(back.translation, [0.0, 0.0, 0.0]);
        approx3(back.scale, [1.0, 1.0, 1.0]);
        approx(back.rotation[3], 1.0);
    }

    #[test]
    fn yaw_ninety_maps_x_to_y() {
        let q = euler_deg_to_quat([0.0, 0.0, 90.0]);
        let m = trs_to_matrix(&xf([0.0, 0.0, 0.0], q, [1.0, 1.0, 1.0]));
        approx3(transform_point(&m, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        let euler = quat_to_euler_deg(q);
        approx(euler[0], 0.0);
        approx(euler[1], 0.0);
        approx(euler[2], 90.0);
    }

    #[test]
    fn compose_scale_yaw_translate() {
        let q = euler_deg_to_quat([0.0, 0.0, 90.0]);
        let src = xf([1.0, 2.0, 3.0], q, [2.0, 1.0, 1.0]);
        let m = trs_to_matrix(&src);
        // (1,0,0) → scale (2,0,0) → yaw (0,2,0) → translate (1,4,3)
        approx3(transform_point(&m, [1.0, 0.0, 0.0]), [1.0, 4.0, 3.0]);
        let back = matrix_to_trs(&m);
        approx3(back.translation, src.translation);
        approx3(back.scale, src.scale);
        let again = trs_to_matrix(&back);
        approx3(transform_point(&again, [1.0, 0.0, 0.0]), [1.0, 4.0, 3.0]);
    }

    #[test]
    fn euler_roundtrip() {
        let src = [20.0, -15.0, 40.0];
        let q = euler_deg_to_quat(src);
        let back = quat_to_euler_deg(q);
        approx3(back, src);
        approx(degrees_to_radians(180.0), std::f32::consts::PI);
        approx(radians_to_degrees(std::f32::consts::PI), 180.0);
    }

    #[test]
    fn invert_restores_point() {
        let q = euler_deg_to_quat([12.0, -8.0, 33.0]);
        let src = xf([-4.0, 2.5, 9.0], q, [2.0, 0.5, 3.0]);
        let m = trs_to_matrix(&src);
        let inv = invert_matrix(&m);
        let p = [0.4, -1.2, 0.7];
        approx3(transform_point(&inv, transform_point(&m, p)), p);
        let uniform = xf([-4.0, 2.5, 9.0], q, [2.0, 2.0, 2.0]);
        let dto = invert_trs(&uniform);
        let via = trs_to_matrix(&dto);
        let forward = trs_to_matrix(&uniform);
        approx3(transform_point(&via, transform_point(&forward, p)), p);
    }

    #[test]
    fn ray_aabb_hit_miss_and_inside() {
        let min = [-0.5, -0.5, -0.5];
        let max = [0.5, 0.5, 0.5];
        let hit = ray_aabb([-5.0, 0.0, 0.0], [1.0, 0.0, 0.0], min, max).unwrap();
        approx(hit, 4.5);
        assert!(ray_aabb([-5.0, 0.0, 0.0], [0.0, 1.0, 0.0], min, max).is_none());
        assert!(ray_aabb([2.0, 0.0, 0.0], [1.0, 0.0, 0.0], min, max).is_none());
        let inside = ray_aabb([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], min, max).unwrap();
        approx(inside, 0.0);
    }
}
