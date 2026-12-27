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
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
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
            orientation: xr::Quaternionf { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
            position: xr::Vector3f { x: 1.0, y: 2.0, z: 3.0 },
        };
        let matrix = view(pose);
        assert_eq!([matrix.data[0][3], matrix.data[1][3], matrix.data[2][3]], [-1.0, -2.0, -3.0]);
    }
}
