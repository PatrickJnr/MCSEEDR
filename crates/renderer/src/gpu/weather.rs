use super::frame::FrameGlobals;
use crate::sky::JarRandom;

pub const RAIN_RADIUS: i32 = 10;

pub(super) type Streak = [[f32; 4]; 3];

fn column_offset(x: i32, z: i32, ticks: i64, partial: f32, snow: bool) -> [f32; 2] {
    let along = x
        .wrapping_mul(x)
        .wrapping_mul(3121)
        .wrapping_add(x.wrapping_mul(45_238_971));
    let across = z
        .wrapping_mul(z)
        .wrapping_mul(418_711)
        .wrapping_add(z.wrapping_mul(13_761));
    let mut random = JarRandom::new(i64::from(along ^ across));
    let age = (ticks & 131_071) as f32;
    if snow {
        let clock = age + partial;
        let first = random.next_double();
        let drift = random.next_gaussian_pair().map(|value| value as f32);
        let second = random.next_double();
        let fall = -((ticks & 511) as f32 + partial) / 512.0;
        return [
            (first + f64::from(clock * 0.01 * drift[0])) as f32,
            fall + (second + f64::from(clock * drift[1] * 0.001)) as f32,
        ];
    }
    let shift = (along.wrapping_add(across) & 255) as f32;
    let speed = 3.0 + random.next_float();
    [0.0, (-(age + shift + partial) / 32.0 * speed) % 32.0]
}

pub(super) fn streaks(view: &FrameGlobals, anchor: [f64; 3]) -> Vec<Streak> {
    let eye = view.camera.eye;
    let clock = view.time.max(0.0) * 20.0;
    let (ticks, partial) = (clock.floor() as i64, clock.fract() as f32);
    let reach = f64::from(RAIN_RADIUS * RAIN_RADIUS);
    let place = |column: &super::frame::RainColumn| {
        let from_eye = [
            f64::from(column.x) - eye[0].floor(),
            f64::from(column.z) - eye[2].floor(),
        ];
        let length = from_eye[0].hypot(from_eye[1]);
        if length == 0.0 || column.top <= column.bottom {
            return None;
        }
        let center = [f64::from(column.x) + 0.5, f64::from(column.z) + 0.5];
        let away = (center[0] - eye[0]).powi(2) + (center[1] - eye[2]).powi(2);
        let near = if column.snow { 0.8 } else { 1.0 };
        let alpha = near + (0.5 - near) * (away / reach).min(1.0) as f32;
        let [u, v] = column_offset(column.x, column.z, ticks, partial, column.snow);
        let lifted = |level: f32| (level * 3.0 + 1.0) / 4.0;
        let light = if column.snow {
            [lifted(column.sky), lifted(column.block)]
        } else {
            [column.sky, column.block]
        };
        Some([
            [
                (center[0] - anchor[0]) as f32,
                (column.bottom - anchor[1]) as f32,
                (center[1] - anchor[2]) as f32,
                (column.top - anchor[1]) as f32,
            ],
            [
                (-from_eye[1] / length * 0.5) as f32,
                (from_eye[0] / length * 0.5) as f32,
                u,
                v,
            ],
            [
                light[0],
                light[1],
                f32::from(u8::from(column.snow)),
                alpha * view.rain.clamp(0.0, 1.0),
            ],
        ])
    };
    view.rain_columns.iter().filter_map(place).collect()
}

#[cfg(test)]
mod tests {
    use super::super::frame::RainColumn;
    use super::*;
    use crate::camera::Camera;

    #[test]
    fn streaks_face_the_camera_and_fall() {
        let column = |x, snow| RainColumn {
            x,
            z: 5,
            bottom: 60.0,
            top: 80.0,
            sky: 1.0,
            block: 0.0,
            snow,
        };
        let mut view = FrameGlobals {
            camera: Camera::look_at([5.5, 70.0, 5.5], [9.0, 70.0, 5.5], 70.0),
            rain: 1.0,
            rain_columns: vec![column(5, false), column(8, false), column(13, true)],
            ..FrameGlobals::default()
        };
        let anchor = [5.0, 70.0, 5.0];
        let first = streaks(&view, anchor);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0][0], [3.5, -10.0, 0.5, 10.0]);
        assert_eq!(first[0][1][..2], [0.0, 0.5]);
        assert!(first[0][2][3] > first[1][2][3]);
        assert_eq!(first[1][2][0], 1.0);
        view.time = 0.05;
        let second = streaks(&view, anchor);
        let fallen = (first[0][1][3] - second[0][1][3]).rem_euclid(32.0);
        assert!((0.09..0.13).contains(&fallen));
    }
}
