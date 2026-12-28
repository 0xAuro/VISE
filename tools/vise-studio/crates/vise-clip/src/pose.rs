//! Euler degrees to a `vise.anim.pose` rotation the live ped preview can eval.
//!
//! Rotation is intrinsic Z-up: roll about X, pitch about Y, yaw about Z,
//! composed as `Rz(yaw) * Ry(pitch) * Rx(roll)`. `w` is kept non-negative,
//! matching the clip compiler.

use vise_studio_api::{StudioError, StudioResult};

/// Safe Luau that poses one bone on `vise.ped` through `vise.anim.pose.set`.
///
/// The snippet contains only numeric literals. Non-finite angles are rejected.
pub fn build_fk_pose_luau(bone_id: u32, pitch_deg: f32, yaw_deg: f32, roll_deg: f32) -> String {
    match quat_from_euler(pitch_deg, yaw_deg, roll_deg) {
        Ok([x, y, z, w]) => format!(
            "-- VISE anim_pose live FK preview\n\
             local bone = {bone_id}\n\
             local ped = vise.ped.local_player()\n\
             if ped ~= nil and vise.anim ~= nil and vise.anim.pose ~= nil then\n\
             \tvise.anim.pose.set(ped, bone, {{ rot = {{ x = {x}, y = {y}, z = {z}, w = {w} }}, weight = 1 }})\n\
             end\n",
            x = fmt_num(x),
            y = fmt_num(y),
            z = fmt_num(z),
            w = fmt_num(w),
        ),
        Err(_) => String::new(),
    }
}

/// Same snippet, with an error when an angle is not finite.
pub fn build_fk_pose_luau_checked(
    bone_id: u32,
    pitch_deg: f32,
    yaw_deg: f32,
    roll_deg: f32,
) -> StudioResult<String> {
    let [x, y, z, w] = quat_from_euler(pitch_deg, yaw_deg, roll_deg)?;
    let text = format!(
        "-- VISE anim_pose live FK preview\n\
         local bone = {bone_id}\n\
         local ped = vise.ped.local_player()\n\
         if ped ~= nil and vise.anim ~= nil and vise.anim.pose ~= nil then\n\
         \tvise.anim.pose.set(ped, bone, {{ rot = {{ x = {x}, y = {y}, z = {z}, w = {w} }}, weight = 1 }})\n\
         end\n",
        x = fmt_num(x),
        y = fmt_num(y),
        z = fmt_num(z),
        w = fmt_num(w),
    );
    Ok(text)
}

fn quat_from_euler(pitch_deg: f32, yaw_deg: f32, roll_deg: f32) -> StudioResult<[f32; 4]> {
    if ![pitch_deg, yaw_deg, roll_deg].iter().all(|v| v.is_finite()) {
        return Err(StudioError::invalid_argument(
            "pitch, yaw, and roll must be finite degrees",
        ));
    }
    let pitch = (pitch_deg as f64).to_radians() * 0.5;
    let yaw = (yaw_deg as f64).to_radians() * 0.5;
    let roll = (roll_deg as f64).to_radians() * 0.5;
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    let mut x = sr * cp * cy - cr * sp * sy;
    let mut y = cr * sp * cy + sr * cp * sy;
    let mut z = cr * cp * sy - sr * sp * cy;
    let mut w = cr * cp * cy + sr * sp * sy;
    if w < 0.0 {
        x = -x;
        y = -y;
        z = -z;
        w = -w;
    }
    Ok([x as f32, y as f32, z as f32, w as f32])
}

fn fmt_num(v: f32) -> String {
    let mut s = format!("{v:.8}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_pose_is_a_safe_snippet() {
        let text = build_fk_pose_luau(7, 0.0, 0.0, 0.0);
        assert!(text.contains("local bone = 7"));
        assert!(text.contains("vise.ped.local_player()"));
        assert!(text.contains("vise.anim.pose.set"));
        assert!(text.contains("w = 1"));
        assert!(text.contains("x = 0"));
        assert!(!text.contains("--[["));
        assert!(!text.contains("loadstring"));
        let checked = build_fk_pose_luau_checked(7, 0.0, 0.0, 0.0).unwrap();
        assert_eq!(checked, text);
    }

    #[test]
    fn yaw_90_is_a_unit_quaternion() {
        let text = build_fk_pose_luau(1, 0.0, 90.0, 0.0);
        assert!(text.contains("z = "));
        assert!(text.contains("w = "));
        let q = quat_from_euler(0.0, 90.0, 0.0).unwrap();
        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        assert!((len - 1.0).abs() < 1.0e-5);
        assert!(q[3] >= 0.0);
        assert!((q[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1.0e-5);
    }

    #[test]
    fn non_finite_angles_are_refused() {
        assert!(build_fk_pose_luau(1, f32::NAN, 0.0, 0.0).is_empty());
        let err = build_fk_pose_luau_checked(1, f32::INFINITY, 0.0, 0.0).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidArgument);
    }
}
