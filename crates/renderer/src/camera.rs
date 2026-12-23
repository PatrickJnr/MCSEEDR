#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub up: [f64; 3],
    pub fov_y_deg: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraBasis {
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub forward: [f64; 3],
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn normalize(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !length.is_finite() || length < 1e-12 {
        return None;
    }
    Some([v[0] / length, v[1] / length, v[2] / length])
}

impl Camera {
    pub fn look_at(eye: [f64; 3], target: [f64; 3], fov_y_deg: f64) -> Self {
        Self {
            eye,
            target,
            up: [0.0, 1.0, 0.0],
            fov_y_deg,
        }
    }

    pub fn basis(&self) -> Option<CameraBasis> {
        let forward = normalize(sub(self.target, self.eye))?;
        let right = normalize(cross(forward, self.up))?;
        let up = cross(right, forward);
        Some(CameraBasis { right, up, forward })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    pub target: [f64; 3],
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub distance: f64,
    pub fov_y_deg: f64,
}

impl OrbitCamera {
    pub fn new(target: [f64; 3], yaw_deg: f64, pitch_deg: f64, distance: f64) -> Self {
        Self {
            target,
            yaw_deg,
            pitch_deg: pitch_deg.clamp(-89.0, 89.0),
            distance: distance.max(0.5),
            fov_y_deg: 60.0,
        }
    }

    pub fn eye(&self) -> [f64; 3] {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.clamp(-89.0, 89.0).to_radians();
        let horizontal = self.distance * pitch.cos();
        [
            self.target[0] + horizontal * yaw.sin(),
            self.target[1] + self.distance * pitch.sin(),
            self.target[2] + horizontal * yaw.cos(),
        ]
    }

    pub fn camera(&self) -> Camera {
        Camera::look_at(self.eye(), self.target, self.fov_y_deg)
    }

    pub fn orbit(&mut self, delta_yaw_deg: f64, delta_pitch_deg: f64) {
        self.yaw_deg = (self.yaw_deg + delta_yaw_deg).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg + delta_pitch_deg).clamp(-89.0, 89.0);
    }

    pub fn zoom(&mut self, factor: f64) {
        self.distance = (self.distance * factor).clamp(0.5, 20_000.0);
    }

    pub fn pan(&mut self, right: f64, up: f64) {
        let Some(basis) = self.camera().basis() else {
            return;
        };
        for axis in 0..3 {
            self.target[axis] += basis.right[axis] * right + basis.up[axis] * up;
        }
    }
}

pub fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k][row] * b[col][k];
            }
            out[col][row] = sum;
        }
    }
    out
}

pub fn perspective_matrix(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let mut m = [[0.0f32; 4]; 4];
    m[0][0] = f / aspect.max(1e-4);
    m[1][1] = f;
    m[2][2] = far / (near - far);
    m[2][3] = -1.0;
    m[3][2] = (far * near) / (near - far);
    m
}

pub fn ortho_matrix(half_height: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let half_width = half_height * aspect.max(1e-4);
    let mut m = [[0.0f32; 4]; 4];
    m[0][0] = 1.0 / half_width.max(1e-4);
    m[1][1] = 1.0 / half_height.max(1e-4);
    m[2][2] = -1.0 / (far - near).max(1e-4);
    m[3][2] = -near / (far - near).max(1e-4);
    m[3][3] = 1.0;
    m
}

pub fn orthographic_view_projection(
    eye_rel: [f32; 3],
    target_rel: [f32; 3],
    half_height: f32,
    aspect: f32,
    near: f32,
    far: f32,
) -> [[f32; 4]; 4] {
    let view = look_at_view(eye_rel, target_rel, [0.0, 1.0, 0.0]);
    let proj = ortho_matrix(half_height, aspect, near, far);
    mat4_mul(proj, view)
}

pub fn look_at_view(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let eye = [eye[0] as f64, eye[1] as f64, eye[2] as f64];
    let target = [target[0] as f64, target[1] as f64, target[2] as f64];
    let up = [up[0] as f64, up[1] as f64, up[2] as f64];
    let forward = normalize(sub(target, eye)).unwrap_or([0.0, 0.0, -1.0]);
    let right = normalize(cross(forward, up)).unwrap_or([1.0, 0.0, 0.0]);
    let true_up = cross(right, forward);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut m = [[0.0f32; 4]; 4];
    m[0] = [
        right[0] as f32,
        true_up[0] as f32,
        -(forward[0] as f32),
        0.0,
    ];
    m[1] = [
        right[1] as f32,
        true_up[1] as f32,
        -(forward[1] as f32),
        0.0,
    ];
    m[2] = [
        right[2] as f32,
        true_up[2] as f32,
        -(forward[2] as f32),
        0.0,
    ];
    m[3] = [
        -dot(right, eye) as f32,
        -dot(true_up, eye) as f32,
        dot(forward, eye) as f32,
        1.0,
    ];
    m
}

pub fn view_projection_matrix(
    eye_rel: [f32; 3],
    target_rel: [f32; 3],
    fov_y_deg: f64,
    aspect: f32,
    near: f32,
    far: f32,
) -> [[f32; 4]; 4] {
    let view = look_at_view(eye_rel, target_rel, [0.0, 1.0, 0.0]);
    let proj = perspective_matrix(
        fov_y_deg.clamp(1.0, 179.0).to_radians() as f32,
        aspect,
        near,
        far,
    );
    mat4_mul(proj, view)
}

pub fn camera_axes(forward: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let f = normalize([forward[0] as f64, forward[1] as f64, forward[2] as f64])
        .unwrap_or([0.0, 0.0, -1.0]);
    let right = normalize(cross(f, [0.0, 1.0, 0.0])).unwrap_or([1.0, 0.0, 0.0]);
    let up = cross(right, f);
    (
        [right[0] as f32, right[1] as f32, right[2] as f32],
        [up[0] as f32, up[1] as f32, up[2] as f32],
    )
}

pub fn project_ndc(mvp: &[[f32; 4]; 4], point: [f32; 3]) -> Option<[f32; 2]> {
    let x = mvp[0][0] * point[0] + mvp[1][0] * point[1] + mvp[2][0] * point[2] + mvp[3][0];
    let y = mvp[0][1] * point[0] + mvp[1][1] * point[1] + mvp[2][1] * point[2] + mvp[3][1];
    let w = mvp[0][3] * point[0] + mvp[1][3] * point[1] + mvp[2][3] * point[2] + mvp[3][3];
    if w <= 1e-5 {
        return None;
    }
    Some([x / w, y / w])
}

#[cfg(test)]
mod tests {
    use super::{Camera, OrbitCamera, ortho_matrix, orthographic_view_projection, project_ndc};

    #[test]
    fn orbit_camera_keeps_distance() {
        let orbit = OrbitCamera::new([10.0, 70.0, -5.0], 35.0, 25.0, 80.0);
        let eye = orbit.eye();
        let dx = eye[0] - 10.0;
        let dy = eye[1] - 70.0;
        let dz = eye[2] + 5.0;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        assert!((distance - 80.0).abs() < 1e-9);
        assert!(orbit.camera().basis().is_some());
    }

    #[test]
    fn orbit_and_zoom_clamp() {
        let mut orbit = OrbitCamera::new([0.0, 0.0, 0.0], 0.0, 0.0, 10.0);
        orbit.orbit(725.0, 200.0);
        assert!((orbit.yaw_deg - 5.0).abs() < 1e-9);
        assert_eq!(orbit.pitch_deg, 89.0);
        orbit.zoom(1e-9);
        assert_eq!(orbit.distance, 0.5);
    }

    #[test]
    fn ortho_projects_parallel_without_divergence() {
        let proj = ortho_matrix(20.0, 2.0, 1.0, 101.0);
        let near = [0.0, 0.0, -1.0, 1.0];
        let far = [0.0, 0.0, -101.0, 1.0];
        let transform = |p: [f32; 4]| -> [f32; 4] {
            let mut out = [0.0f32; 4];
            for row in 0..4 {
                for col in 0..4 {
                    out[row] += proj[col][row] * p[col];
                }
            }
            out
        };
        let a = transform(near);
        let b = transform(far);
        assert!((a[2] - 0.0).abs() < 1e-6);
        assert!((b[2] - 1.0).abs() < 1e-6);
        assert!((a[3] - 1.0).abs() < 1e-6);
        assert!((b[3] - 1.0).abs() < 1e-6);
        let edge = transform([40.0, 20.0, -50.0, 1.0]);
        assert!((edge[0] - 1.0).abs() < 1e-6);
        assert!((edge[1] - 1.0).abs() < 1e-6);
        assert!((edge[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn ortho_screen_ray_hits_point() {
        let eye = [10.0, 40.0, 10.0];
        let target = [0.0, 0.0, 0.0];
        let aspect = 1.5;
        let half_height = 24.0;
        let mvp = orthographic_view_projection(eye, target, half_height, aspect, 1.0, 200.0);
        let camera = Camera::look_at(
            [eye[0] as f64, eye[1] as f64, eye[2] as f64],
            [target[0] as f64, target[1] as f64, target[2] as f64],
            60.0,
        );
        let basis = camera.basis().unwrap();
        let point = [
            target[0] as f64 + basis.right[0] * 9.0 + basis.up[0] * -6.0,
            target[1] as f64 + basis.right[1] * 9.0 + basis.up[1] * -6.0,
            target[2] as f64 + basis.right[2] * 9.0 + basis.up[2] * -6.0,
        ];
        let ndc = project_ndc(
            &mvp,
            [
                (point[0] - eye[0] as f64) as f32,
                (point[1] - eye[1] as f64) as f32,
                (point[2] - eye[2] as f64) as f32,
            ],
        )
        .unwrap();
        let origin = [
            eye[0] as f64
                + basis.right[0] * ndc[0] as f64 * aspect as f64 * half_height as f64
                + basis.up[0] * ndc[1] as f64 * half_height as f64,
            eye[1] as f64
                + basis.right[1] * ndc[0] as f64 * aspect as f64 * half_height as f64
                + basis.up[1] * ndc[1] as f64 * half_height as f64,
            eye[2] as f64
                + basis.right[2] * ndc[0] as f64 * aspect as f64 * half_height as f64
                + basis.up[2] * ndc[1] as f64 * half_height as f64,
        ];
        let along = (point[0] - origin[0]) * basis.forward[0]
            + (point[1] - origin[1]) * basis.forward[1]
            + (point[2] - origin[2]) * basis.forward[2];
        let hit = [
            origin[0] + basis.forward[0] * along,
            origin[1] + basis.forward[1] * along,
            origin[2] + basis.forward[2] * along,
        ];
        for axis in 0..3 {
            assert!((hit[axis] - point[axis]).abs() < 1e-3);
        }
    }

    #[test]
    fn basis_is_orthonormal() {
        let camera = Camera::look_at([3.0, 4.0, 5.0], [0.0, 0.0, 0.0], 60.0);
        let basis = camera.basis().unwrap();
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        assert!(dot(basis.right, basis.up).abs() < 1e-9);
        assert!(dot(basis.right, basis.forward).abs() < 1e-9);
        assert!((dot(basis.forward, basis.forward) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn sky_axes_match_camera_basis() {
        let camera = Camera::look_at([10.0, 70.0, 20.0], [15.0, 60.0, 5.0], 60.0);
        let basis = camera.basis().unwrap();
        let forward = [
            basis.forward[0] as f32,
            basis.forward[1] as f32,
            basis.forward[2] as f32,
        ];
        let (right, up) = super::camera_axes(forward);
        for axis in 0..3 {
            assert!((right[axis] as f64 - basis.right[axis]).abs() < 1e-5);
            assert!((up[axis] as f64 - basis.up[axis]).abs() < 1e-5);
        }
        assert!(up[1] > 0.0);
    }
}
