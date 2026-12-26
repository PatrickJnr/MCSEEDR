use super::frame::{Frame, FrameGlobals};
use mcseedr_core::Particle;

pub(super) type Quad = [[f32; 4]; 3];

const GLOWING: f32 = 2.0;
const CORNER: f64 = 1.5;

pub(super) fn specks(view: &FrameGlobals, frame: &Frame) -> [Vec<Quad>; 2] {
    let (eye, target) = (view.camera.eye, view.camera.target);
    let depth = |particle: &Particle| -> f64 {
        let along = |axis: usize| (particle.at[axis] - eye[axis]) * (target[axis] - eye[axis]);
        (0..3).map(along).sum()
    };
    let is_seen = |particle: &&Particle| {
        let reach = f64::from(particle.size) * CORNER;
        frame.sees(
            particle.at.map(|part| part - reach),
            particle.at.map(|part| part + reach),
        )
    };
    let mut seen: Vec<&Particle> = view.particles.iter().filter(is_seen).collect();
    seen.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    let pack = |particle: &&Particle| {
        let [x, y, z] = std::array::from_fn(|axis| (particle.at[axis] - frame.anchor[axis]) as f32);
        let glow = particle.block + if particle.glows { GLOWING } else { 0.0 };
        let [r, g, b] = particle.color;
        [
            [x, y, z, particle.size],
            [particle.roll, particle.sky, glow, f32::from(particle.tile)],
            [r, g, b, particle.alpha],
        ]
    };
    let submerged = view.water_surface.is_some();
    [true, false].map(|across| {
        let side = seen
            .iter()
            .filter(|particle| (particle.wet != submerged) == across);
        side.map(pack).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;

    fn drawn(water_surface: Option<f64>) -> [Vec<f32>; 2] {
        let particle = |z: f64, wet: bool| Particle {
            at: [0.0, 64.0, z],
            size: 0.1,
            roll: 0.0,
            tile: 3,
            color: [1.0; 3],
            alpha: 1.0,
            sky: 1.0,
            block: 0.5,
            glows: false,
            wet,
        };
        let view = FrameGlobals {
            camera: Camera::look_at([0.0, 64.0, 0.0], [0.0, 64.0, 1.0], 70.0),
            water_surface,
            particles: vec![
                particle(4.0, false),
                particle(9.0, true),
                particle(-5.0, false),
                particle(7.0, false),
                particle(2.0, true),
            ],
            ..FrameGlobals::default()
        };
        let frame = Frame::new(&view, [1600, 900], 0, None);
        let far = |quad: &Quad| (f64::from(quad[0][2]) + frame.anchor[2]) as f32;
        specks(&view, &frame).map(|side| side.iter().map(far).collect())
    }

    #[test]
    fn far_particles_come_first_and_water_covers_the_other_side() {
        assert_eq!(drawn(None), [vec![9.0, 2.0], vec![7.0, 4.0]]);
        assert_eq!(drawn(Some(70.0)), [vec![7.0, 4.0], vec![9.0, 2.0]]);
    }
}
