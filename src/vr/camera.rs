//! Vulkan camera matrices for an OpenXR view. OpenXR and main.frame both use
//! right-handed coordinates with +Y up and -Z forward.

use crate::math::Mat4;
use openxr as xr;

/// Builds an off-axis Vulkan projection from the FOV supplied for one eye.
/// The existing desktop camera uses a symmetric 45-degree FOV, which would
/// distort stereo images and ignore the headset's lens geometry.
pub fn projection(fov: xr::Fovf, near: f32, far: f32) -> Mat4 {
    assert!(near > 0.0 && far > near);
    let left = fov.angle_left.tan();
    let right = fov.angle_right.tan();
    let down = fov.angle_down.tan();
    let up = fov.angle_up.tan();
    let mut result = Mat4::zero();
    result.data[0][0] = 2.0 / (right - left);
    result.data[0][2] = (right + left) / (right - left);
    // main.frame flips Y in the projection matrix for Vulkan.
    result.data[1][1] = -2.0 / (up - down);
    result.data[1][2] = -(up + down) / (up - down);
    result.data[2][2] = far / (near - far);
    result.data[2][3] = far * near / (near - far);
    result.data[3][2] = -1.0;
    result
}

/// Inverts the tracked eye pose to obtain the scene view matrix.
pub fn view(pose: xr::Posef) -> Mat4 {
    let q = pose.orientation;
    let length = (q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w).sqrt();
    assert!(length > 0.0);
    let (x, y, z, w) = (q.x / length, q.y / length, q.z / length, q.w / length);
    let rotation = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let mut result = Mat4::identity();
    let position = [pose.position.x, pose.position.y, pose.position.z];
    for row in 0..3 {
        for column in 0..3 {
            result.data[row][column] = rotation[column][row];
        }
        result.data[row][3] = -(0..3)
            .map(|column| result.data[row][column] * position[column])
            .sum::<f32>();
    }
    result
}

/// Tracked eye pose in the reference space (the inverse of `view`).
pub fn pose_matrix(pose: xr::Posef) -> Mat4 {
    let q = pose.orientation;
    let length = (q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w).sqrt();
    let (x, y, z, w) = (q.x / length, q.y / length, q.z / length, q.w / length);
    let mut result = Mat4::identity();
    result.data[0][0] = 1.0 - 2.0 * (y * y + z * z);
    result.data[0][1] = 2.0 * (x * y - z * w);
    result.data[0][2] = 2.0 * (x * z + y * w);
    result.data[1][0] = 2.0 * (x * y + z * w);
    result.data[1][1] = 1.0 - 2.0 * (x * x + z * z);
    result.data[1][2] = 2.0 * (y * z - x * w);
    result.data[2][0] = 2.0 * (x * z - y * w);
    result.data[2][1] = 2.0 * (y * z + x * w);
    result.data[2][2] = 1.0 - 2.0 * (x * x + y * y);
    result.data[0][3] = pose.position.x;
    result.data[1][3] = pose.position.y;
    result.data[2][3] = pose.position.z;
    result
}

/// Center of the two eyes; use it for recentering without losing eye separation.
pub fn head_pose(views: &[xr::View]) -> xr::Posef {
    let left = views[0].pose;
    let right = views[1].pose;
    xr::Posef {
        orientation: left.orientation,
        position: xr::Vector3f {
            x: (left.position.x + right.position.x) * 0.5,
            y: (left.position.y + right.position.y) * 0.5,
            z: (left.position.z + right.position.z) * 0.5,
        },
    }
}

/// Smooth noisy phone tracking while retaining the per-eye stereo offset.
pub fn smoothed_views(
    views: &[xr::View],
    filtered: &mut Option<xr::Posef>,
    alpha: f32,
) -> [xr::View; 2] {
    let current = head_pose(views);
    let previous = filtered.unwrap_or(current);
    let a = alpha.clamp(0.0, 1.0);
    let lerp = |old: f32, new: f32| old + (new - old) * a;
    let mut orientation = xr::Quaternionf {
        x: current.orientation.x,
        y: current.orientation.y,
        z: current.orientation.z,
        w: current.orientation.w,
    };
    let dot = previous.orientation.x * orientation.x
        + previous.orientation.y * orientation.y
        + previous.orientation.z * orientation.z
        + previous.orientation.w * orientation.w;
    if dot < 0.0 {
        orientation.x = -orientation.x;
        orientation.y = -orientation.y;
        orientation.z = -orientation.z;
        orientation.w = -orientation.w;
    }
    orientation.x = lerp(previous.orientation.x, orientation.x);
    orientation.y = lerp(previous.orientation.y, orientation.y);
    orientation.z = lerp(previous.orientation.z, orientation.z);
    orientation.w = lerp(previous.orientation.w, orientation.w);
    let length = (orientation.x * orientation.x
        + orientation.y * orientation.y
        + orientation.z * orientation.z
        + orientation.w * orientation.w)
        .sqrt();
    orientation.x /= length;
    orientation.y /= length;
    orientation.z /= length;
    orientation.w /= length;
    let next = xr::Posef {
        orientation,
        position: xr::Vector3f {
            x: lerp(previous.position.x, current.position.x),
            y: lerp(previous.position.y, current.position.y),
            z: lerp(previous.position.z, current.position.z),
        },
    };
    *filtered = Some(next);
    let mut output = [views[0], views[1]];
    for (out, original) in output.iter_mut().zip(views) {
        out.pose.orientation = next.orientation;
        out.pose.position.x = next.position.x + original.pose.position.x - current.position.x;
        out.pose.position.y = next.position.y + original.pose.position.y - current.position.y;
        out.pose.position.z = next.position.z + original.pose.position.z - current.position.z;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_fov_matches_desktop_projection() {
        let half = 45.0_f32.to_radians() / 2.0;
        let fov = xr::Fovf {
            angle_left: -half,
            angle_right: half,
            angle_up: half,
            angle_down: -half,
        };
        let actual = projection(fov, 0.1, 100.0);
        let expected = Mat4::perspective(45.0_f32.to_radians(), 1.0, 0.1, 100.0);
        for row in 0..4 {
            for column in 0..4 {
                assert!((actual.data[row][column] - expected.data[row][column]).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn asymmetric_fov_shifts_projection_center() {
        let fov = xr::Fovf {
            angle_left: -0.5,
            angle_right: 0.8,
            angle_up: 0.7,
            angle_down: -0.6,
        };
        let matrix = projection(fov, 0.1, 100.0);
        assert!(matrix.data[0][2] > 0.0);
        assert!(matrix.data[1][2] < 0.0);
    }

    #[test]
    fn tracked_position_is_inverted_for_view() {
        let pose = xr::Posef {
            orientation: xr::Quaternionf {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            position: xr::Vector3f {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        };
        let matrix = view(pose);
        assert_eq!(
            [matrix.data[0][3], matrix.data[1][3], matrix.data[2][3]],
            [-1.0, -2.0, -3.0]
        );
    }

    #[test]
    fn initial_head_pose_recenters_scene_without_losing_stereo_offset() {
        let pose = xr::Posef {
            orientation: xr::Quaternionf {
                x: 0.0,
                y: 0.5_f32.sqrt(),
                z: 0.0,
                w: 0.5_f32.sqrt(),
            },
            position: xr::Vector3f {
                x: 2.0,
                y: 1.0,
                z: 3.0,
            },
        };
        let result = Mat4::multiply(&view(pose), &pose_matrix(pose));
        for row in 0..4 {
            for col in 0..4 {
                let expected = if row == col { 1.0 } else { 0.0 };
                assert!((result.data[row][col] - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn smoothing_retains_eye_separation() {
        let mut views = [xr::View::default(), xr::View::default()];
        views[0].pose.orientation.w = 1.0;
        views[1].pose.orientation.w = 1.0;
        views[0].pose.position.x = -0.032;
        views[1].pose.position.x = 0.032;
        let mut filtered = None;
        let output = smoothed_views(&views, &mut filtered, 0.35);
        assert!((output[1].pose.position.x - output[0].pose.position.x - 0.064).abs() < 1e-6);
    }
}
