fn end_flash_parameters(ticks: i64) -> (i32, i32, f32, f32) {
    let mut random = JarRandom::new(ticks / 600);
    let _ = random.next(24);
    let offset = random.next(31) % 201;
    let max_duration = 380.min(600 - offset);
    let duration = 100 + random.next(31) % (max_duration - 100 + 1);
    let x_angle = random.next_float() * 70.0 - 60.0;
    let y_angle = random.next_float() * 360.0 - 180.0;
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

pub(crate) struct JarRandom {
    state: i64,
}

impl JarRandom {
    pub(crate) fn new(seed: i64) -> Self {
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

    pub(crate) fn next_float(&mut self) -> f32 {
        (self.next(24) as f32) * 5.9604645e-8
    }

    pub(crate) fn next_gaussian_pair(&mut self) -> [f64; 2] {
        loop {
            let pair = [(); 2].map(|()| self.next_double() * 2.0 - 1.0);
            let square = pair[0] * pair[0] + pair[1] * pair[1];
            if square < 1.0 && square != 0.0 {
                let factor = (-2.0 * square.ln() / square).sqrt();
                return pair.map(|value| value * factor);
            }
        }
    }

    pub(crate) fn next_double(&mut self) -> f64 {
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

pub(crate) fn star_corners() -> Vec<[[f32; 3]; 4]> {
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
    }
}
