//! A camera that turns around a point.

use game_toolkit::prelude::Camera3D;
use glam::Vec3;

/// Where the camera is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    /// The point in the middle of the view.
    pub target: Vec3,
    /// Angle around the vertical axis in radians. 0 looks along -Z.
    pub yaw: f32,
    /// Angle above the horizon in radians.
    pub pitch: f32,
    /// Distance to the target in metres.
    pub distance: f32,
}

impl Orbit {
    /// Vertical field of view in radians.
    pub const FOV_Y: f32 = 0.6;
    /// The range of angles above the horizon.
    const PITCHES: [f32; 2] = [-0.15, 1.5];
    /// The range of distances.
    const DISTANCES: [f32; 2] = [0.04, 250.0];
    /// How fast the camera reaches its goal, as the inverse of the time in seconds.
    const SPEED: f32 = 8.0;

    /// The view of something `size` metres large around `target`.
    pub fn framing(target: Vec3, size: f32) -> Self {
        Self {
            target,
            yaw: 0.5,
            pitch: 0.16,
            distance: size * 2.1,
        }
    }

    /// Where the camera is.
    pub fn eye(&self) -> Vec3 {
        let (sin, cos) = self.pitch.sin_cos();

        self.target + Vec3::new(self.yaw.sin() * cos, sin, self.yaw.cos() * cos) * self.distance
    }

    /// Point the toolkit's `camera` there, but not below the height `floor`, to see up to `far`
    /// metres behind the target.
    pub fn apply(&self, camera: &mut Camera3D, floor: f32, far: f32) {
        let mut eye = self.eye();
        eye.y = eye.y.max(floor);
        camera.eye = eye.to_array();
        camera.target = self.target.to_array();
        camera.fov_y = Self::FOV_Y;
        camera.near = (self.distance * 0.02).clamp(0.005, 0.5);
        camera.far = self.distance + far;
    }

    /// Turn by angles in radians.
    pub fn turn(&mut self, yaw: f32, pitch: f32) {
        self.yaw += yaw;
        self.pitch = (self.pitch + pitch).clamp(Self::PITCHES[0], Self::PITCHES[1]);
    }

    /// Scale the distance.
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(Self::DISTANCES[0], Self::DISTANCES[1]);
    }

    /// Move the target to the right and up, as shares of the height of the view.
    pub fn pan(&mut self, x: f32, y: f32) {
        let forward = (self.target - self.eye()).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let height = 2.0 * (Self::FOV_Y * 0.5).tan() * self.distance;
        self.target += (right * x + right.cross(forward) * y) * height;
        self.target.y = self.target.y.max(0.0);
    }

    /// Glide towards `goal` for `dt` seconds.
    pub fn approach(&mut self, goal: &Self, dt: f32) {
        let t = 1.0 - (-Self::SPEED * dt).exp();
        self.target += (goal.target - self.target) * t;
        self.yaw += (goal.yaw - self.yaw) * t;
        self.pitch += (goal.pitch - self.pitch) * t;
        self.distance *= (goal.distance / self.distance).powf(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_reaches_its_goal() {
        let goal = Orbit::framing(Vec3::Y, 10.0);
        let mut orbit = Orbit::framing(Vec3::ZERO, 1.0);
        for _ in 0..200 {
            orbit.approach(&goal, 0.02);
        }
        assert!((orbit.eye() - goal.eye()).length() < 1e-3);
    }
}
