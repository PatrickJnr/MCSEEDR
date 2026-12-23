pub fn end_flash_parameters(ticks: i64) -> (i32, i32, f32, f32) {
    let mask = (1_i64 << 48) - 1;
    let mut state = ((ticks / 600) ^ 0x0005_DEEC_E66D_i64) & mask;
    let mut next = |bits: u32| -> i64 {
        state = state.wrapping_mul(0x0005_DEEC_E66D_i64).wrapping_add(0xB) & mask;
        state >> (48 - bits)
    };
    let _ = next(24);
    let offset = (next(31) % 201) as i32;
    let max_duration = 380_i64.min(600 - offset as i64);
    let duration = 100 + (next(31) % (max_duration - 100 + 1)) as i32;
    let x_angle = (next(24) as f32 / 16_777_216.0) * 70.0 - 60.0;
    let y_angle = (next(24) as f32 / 16_777_216.0) * 360.0 - 180.0;
    (offset, duration, x_angle, y_angle)
}

fn end_flash_intensity(ticks: i64) -> f32 {
    let (offset, duration, _, _) = end_flash_parameters(ticks);
    let t = (ticks % 600) as i32;
    if t >= offset && t <= offset + duration {
        (((t - offset) as f32) * std::f32::consts::PI / duration as f32).sin()
    } else {
        0.0
    }
}

pub fn end_flash_state(ticks: i64, partial: f32) -> (f32, f32, f32) {
    let (_, _, x_angle, y_angle) = end_flash_parameters(ticks);
    let current = end_flash_intensity(ticks);
    let old = end_flash_intensity(ticks - 1);
    let partial = partial.clamp(0.0, 1.0);
    (old + (current - old) * partial, x_angle, y_angle)
}

struct JarRandom {
    state: i64,
}

impl JarRandom {
    fn new(seed: i64) -> Self {
        Self {
            state: (seed ^ 0x0005_DEEC_E66D_i64) & ((1_i64 << 48) - 1),
        }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.state = self
            .state
            .wrapping_mul(0x0005_DEEC_E66D_i64)
            .wrapping_add(0xB)
            & ((1_i64 << 48) - 1);
        (self.state >> (48 - bits)) as i32
    }

    fn next_float(&mut self) -> f32 {
        (self.next(24) as f32) * 5.9604645e-8
    }

    fn next_double(&mut self) -> f64 {
        let upper = self.next(26) as i64;
        let lower = self.next(27) as i64;
        let combined = (upper << 27) + lower;
        combined as f64 * (1.110223e-16_f32 as f64)
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

pub fn star_corners() -> Vec<[[f32; 3]; 4]> {
    let mut random = JarRandom::new(10842);
    let mut stars = Vec::new();
    for _ in 0..1500 {
        let x = random.next_float() * 2.0 - 1.0;
        let y = random.next_float() * 2.0 - 1.0;
        let z = random.next_float() * 2.0 - 1.0;
        let size = 0.15 + random.next_float() * 0.1;
        let length_sq = x * x + y * y + z * z;
        if length_sq <= 0.010000001 || length_sq >= 1.0 {
            continue;
        }
        let length = length_sq.sqrt();
        let center = [x / length * 100.0, y / length * 100.0, z / length * 100.0];
        let z_rot = (random.next_double() * 3.1415927410125732 * 2.0) as f32;
        let ndir = normalize([-center[0], -center[1], -center[2]]);
        let left = normalize([ndir[2], 0.0, -ndir[0]]);
        let up = cross(ndir, left);
        let sin = (-z_rot).sin();
        let cos = (-z_rot).cos();
        let local = [(size, -size), (size, size), (-size, size), (-size, -size)];
        let mut corners = [[0.0_f32; 3]; 4];
        for (index, (sx, sy)) in local.iter().enumerate() {
            let vx = cos * sx - sin * sy;
            let vy = sin * sx + cos * sy;
            corners[index] = [
                center[0] + left[0] * vx + up[0] * vy,
                center[1] + left[1] * vx + up[1] * vy,
                center[2] + left[2] * vx + up[2] * vy,
            ];
        }
        stars.push(corners);
    }
    stars
}

pub fn star_triangles() -> Vec<[[f32; 3]; 3]> {
    let mut triangles = Vec::new();
    for corners in star_corners() {
        triangles.push([corners[0], corners[1], corners[2]]);
        triangles.push([corners[0], corners[2], corners[3]]);
    }
    triangles
}

pub const STAR_FACE_SIZE: u32 = 1024;

fn cube_face(direction: [f32; 3]) -> usize {
    let ax = direction[0].abs();
    let ay = direction[1].abs();
    let az = direction[2].abs();
    if ax >= ay && ax >= az {
        if direction[0] >= 0.0 { 0 } else { 1 }
    } else if ay >= az {
        if direction[1] >= 0.0 { 2 } else { 3 }
    } else if direction[2] >= 0.0 {
        4
    } else {
        5
    }
}

fn cube_st(face: usize, direction: [f32; 3]) -> (f32, f32) {
    let ax = direction[0].abs().max(1e-6);
    let ay = direction[1].abs().max(1e-6);
    let az = direction[2].abs().max(1e-6);
    match face {
        0 => (-direction[2] / ax, -direction[1] / ax),
        1 => (direction[2] / ax, -direction[1] / ax),
        2 => (direction[0] / ay, direction[2] / ay),
        3 => (direction[0] / ay, -direction[2] / ay),
        4 => (direction[0] / az, -direction[1] / az),
        _ => (-direction[0] / az, -direction[1] / az),
    }
}

fn edge(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn fill_triangle(data: &mut [u8], width: u32, face: usize, points: [[f32; 2]; 3]) {
    let size = STAR_FACE_SIZE as i32;
    let col = (face % 3) as i32 * size;
    let row = (face / 3) as i32 * size;
    let area = edge(points[0], points[1], points[2]);
    if area.abs() < 1e-6 {
        return;
    }
    let min_x = points
        .iter()
        .map(|p| p[0])
        .fold(f32::INFINITY, f32::min)
        .floor() as i32;
    let max_x = points
        .iter()
        .map(|p| p[0])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as i32;
    let min_y = points
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min)
        .floor() as i32;
    let max_y = points
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as i32;
    for y in min_y.max(0)..max_y.min(size) {
        for x in min_x.max(0)..max_x.min(size) {
            let p = [x as f32 + 0.5, y as f32 + 0.5];
            let e0 = edge(points[0], points[1], p);
            let e1 = edge(points[1], points[2], p);
            let e2 = edge(points[2], points[0], p);
            let inside = if area > 0.0 {
                e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
            } else {
                e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
            };
            if inside {
                let index = (row + y) as usize * width as usize + (col + x) as usize;
                data[index] = 255;
            }
        }
    }
}

pub fn star_texture() -> (u32, u32, Vec<u8>) {
    let face = STAR_FACE_SIZE;
    let width = face * 3;
    let height = face * 2;
    let mut data = vec![0_u8; (width * height) as usize];
    for corners in star_corners() {
        let center = [
            (corners[0][0] + corners[1][0] + corners[2][0] + corners[3][0]) * 0.25,
            (corners[0][1] + corners[1][1] + corners[2][1] + corners[3][1]) * 0.25,
            (corners[0][2] + corners[1][2] + corners[2][2] + corners[3][2]) * 0.25,
        ];
        let face_index = cube_face(center);
        let mut points = [[0.0_f32; 2]; 4];
        for (index, corner) in corners.iter().enumerate() {
            let direction = normalize(*corner);
            let (s, t) = cube_st(face_index, direction);
            let u = (s + 1.0) * 0.5;
            let v = (1.0 - t) * 0.5;
            points[index] = [u * face as f32, v * face as f32];
        }
        fill_triangle(
            &mut data,
            width,
            face_index,
            [points[0], points[1], points[2]],
        );
        fill_triangle(
            &mut data,
            width,
            face_index,
            [points[0], points[2], points[3]],
        );
    }
    (width, height, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_flash_interpolates_between_ticks() {
        let mut checked = 0;
        for ticks in 1..1200 {
            let (current, _, _) = end_flash_state(ticks, 1.0);
            let (old, _, _) = end_flash_state(ticks, 0.0);
            let (mid, _, _) = end_flash_state(ticks, 0.5);
            if (current - old).abs() > 1e-6 {
                assert!(mid > old.min(current) && mid < old.max(current));
                assert!((mid - (old + current) * 0.5).abs() < 1e-5);
                checked += 1;
                if checked == 8 {
                    break;
                }
            }
        }
        assert_eq!(checked, 8);
    }

    #[test]
    fn star_field_matches_jar_reference() {
        let corners = star_corners();
        assert_eq!(corners.len(), 780);
        let first = [
            [-53.22471, 70.05602, 47.53239],
            [-53.06845, 70.0037, 47.78352],
            [-53.26902, 69.79545, 47.86493],
            [-53.42527, 69.84777, 47.6138],
        ];
        for (corner, expected) in corners[0].iter().zip(first) {
            for (value, target) in corner.iter().zip(expected) {
                assert!((value - target).abs() < 0.002, "{value} vs {target}");
            }
        }
        let second = [
            [-96.94519, -18.12473, 16.53027],
            [-96.82277, -18.51974, 16.80762],
            [-96.83659, -18.80862, 16.40228],
            [-96.95901, -18.41361, 16.12493],
        ];
        for (corner, expected) in corners[1].iter().zip(second) {
            for (value, target) in corner.iter().zip(expected) {
                assert!((value - target).abs() < 0.002, "{value} vs {target}");
            }
        }
        assert_eq!(star_triangles().len(), 780 * 2);
    }

    #[test]
    fn star_texture_has_pixels_and_face_layout() {
        let (width, height, data) = star_texture();
        assert_eq!((width, height), (STAR_FACE_SIZE * 3, STAR_FACE_SIZE * 2));
        assert_eq!(data.len(), (width * height) as usize);
        let lit = data.iter().filter(|value| **value != 0).count();
        assert!(lit > 1000, "lit pixels {lit}");
    }
}
