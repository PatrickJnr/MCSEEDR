use super::frame::{Frame, FrameGlobals, Matrix, single};
use mcseedr_core::Dimension;

const STEPS: u32 = 16;
const REST: u32 = 32;
const JUMP: f64 = 48.0;
const STILL_WEIGHT: f32 = 0.05;
const MOVING_WEIGHT: f32 = 0.1;

struct Last {
    matrix: Matrix,
    anchor: [f64; 3],
    scene: (Dimension, bool, bool, bool),
}

#[derive(Default)]
pub(super) struct Steady {
    last: Option<Last>,
    frames: u32,
    rest: u32,
    pub(super) turn: usize,
}

fn halton(mut index: u32, base: u32) -> f64 {
    let (mut value, mut part) = (0.0, 1.0);
    while index > 0 {
        part /= f64::from(base);
        value += f64::from(index % base) * part;
        index /= base;
    }
    value
}

pub(super) fn shift(step: u32) -> [f64; 2] {
    match step {
        0 => [0.0; 2],
        _ => [2, 3].map(|base| halton(step, base) - 0.5),
    }
}

impl Steady {
    pub(super) fn step(&self) -> u32 {
        self.frames % STEPS
    }

    pub(super) fn settling(&self) -> bool {
        self.rest < REST
    }

    pub(super) fn follow(&mut self, view: &FrameGlobals, frame: &mut Frame) {
        let scene = (
            view.dimension,
            view.effects.enabled,
            view.ortho_half_height.is_some(),
            view.water_surface.is_some(),
        );
        let near = |last: &Last| {
            let apart = |axis: usize| (last.anchor[axis] - frame.anchor[axis]).abs();
            (0..3).all(|axis| apart(axis) < JUMP)
        };
        let last = self
            .last
            .take()
            .filter(|last| last.scene == scene && near(last));
        let still = last
            .as_ref()
            .is_some_and(|last| last.matrix == frame.matrix && last.anchor == frame.anchor);
        if last.is_none() {
            self.frames = 0;
        }
        self.rest = if still { self.rest + 1 } else { 0 };
        let (least, mode) = match (view.exact, still) {
            (true, _) => (0.0, 2.0),
            (false, true) => (STILL_WEIGHT, 1.0),
            (false, false) => (MOVING_WEIGHT, 0.0),
        };
        frame.uniforms.steady[2] = (1.0 / (self.frames as f32 + 1.0)).max(least);
        frame.uniforms.steady[3] = mode;
        let mut past = last.as_ref().map_or(frame.matrix, |last| last.matrix);
        if let Some(last) = &last {
            for row in 0..4 {
                past[3][row] += (0..3)
                    .map(|axis| past[axis][row] * (frame.anchor[axis] - last.anchor[axis]))
                    .sum::<f64>();
            }
        }
        frame.uniforms.past = single(&past);
        self.last = Some(Last {
            matrix: frame.matrix,
            anchor: frame.anchor,
            scene,
        });
        self.frames = self.frames.wrapping_add(1);
        self.turn = 1 - self.turn;
    }
}
