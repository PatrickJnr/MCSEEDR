use super::steady;
use crate::camera::{Camera, normalize};
use crate::light::Lightmap;
use crate::pack::FACINGS;
use crate::water::WaterParams;
use bytemuck::{Pod, Zeroable};
use mcseedr_core::{Dimension, Particle};
use std::sync::Arc;

pub const CLOUD_BLOCKS_PER_SECOND: f32 = 0.6;
pub(super) const CASCADES: usize = 4;
pub(super) const SHADOW_SIZE: u32 = 2048;
const CASCADE_RADII: [f64; CASCADES] = [24.0, 64.0, 160.0, 400.0];
const CASCADE_SHIFT: [f64; CASCADES] = [0.7, 0.6, 0.0, 0.0];
const CASTER_REACH: f64 = 640.0;
const SKY_TILT: f32 = 0.48;
const ANCHOR_SPAN: f64 = 4096.0;
const CLOUD_SPAN: f64 = 3072.0;
const SEA_LEVEL: f64 = 63.0;

pub(super) type Matrix = [[f64; 4]; 4];
const NOISE_TURN: f64 = 0.618_033_988_75;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effects {
    pub enabled: bool,
    pub bloom: bool,
    pub shadows: bool,
    pub ambient_occlusion: bool,
    pub light_shafts: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: true,
            bloom: true,
            shadows: true,
            ambient_occlusion: true,
            light_shafts: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RainColumn {
    pub x: i32,
    pub z: i32,
    pub bottom: f64,
    pub top: f64,
    pub sky: f32,
    pub block: f32,
    pub snow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub color: [f32; 4],
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AtlasPatch {
    pub at: [u32; 2],
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct FrameGlobals {
    pub size: [u32; 2],
    pub exact: bool,
    pub camera: Camera,
    pub ortho_half_height: Option<f64>,
    pub near: f64,
    pub far: f64,
    pub time: f64,
    pub animate: bool,
    pub chunk_animation: bool,
    pub dimension: Dimension,
    pub effects: Effects,
    pub water: WaterParams,
    pub water_tint: [f32; 3],
    pub water_fog_color: [f32; 3],
    pub water_surface: Option<f64>,
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog: [f32; 4],
    pub sky_fog_end: f32,
    pub sunrise_color: [f32; 4],
    pub sun_angle: f32,
    pub moon_angle: f32,
    pub star_angle: f32,
    pub star_brightness: f32,
    pub moon_phase: u8,
    pub cloud_color: [f32; 4],
    pub cloud_height: f64,
    pub light: Lightmap,
    pub rain: f32,
    pub rain_columns: Vec<RainColumn>,
    pub end_flash: [f32; 3],
    pub particles: Vec<Particle>,
    pub lines: Vec<Line>,
    pub patch: Option<Arc<AtlasPatch>>,
}

impl Default for FrameGlobals {
    fn default() -> Self {
        Self {
            size: [1280, 720],
            exact: false,
            camera: Camera::look_at([0.0, 80.0, 0.0], [0.0, 80.0, 1.0], 70.0),
            ortho_half_height: None,
            near: 0.08,
            far: 1024.0,
            time: 0.0,
            animate: false,
            chunk_animation: false,
            dimension: Dimension::Overworld,
            effects: Effects::default(),
            water: WaterParams::default(),
            water_tint: [0.247, 0.463, 0.894],
            water_fog_color: [0.02, 0.02, 0.2],
            water_surface: None,
            sky_color: [0.471, 0.655, 1.0],
            fog_color: [0.753, 0.847, 1.0],
            fog: [1.0e6, 2.0e6, 1.0e6, 2.0e6],
            sky_fog_end: 512.0,
            sunrise_color: [0.0; 4],
            sun_angle: 0.0,
            moon_angle: std::f32::consts::PI,
            star_angle: 0.0,
            star_brightness: 0.0,
            moon_phase: 0,
            cloud_color: [1.0, 1.0, 1.0, 0.8],
            cloud_height: 192.33,
            light: Lightmap::default(),
            rain: 0.0,
            rain_columns: Vec::new(),
            end_flash: [0.0; 3],
            particles: Vec::new(),
            lines: Vec::new(),
            patch: None,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct Uniforms {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    cascades: [[[f32; 4]; 4]; CASCADES],
    cascade_texel: [f32; 4],
    mirror: [[f32; 4]; 4],
    mirror_place: [f32; 4],
    camera: [f32; 4],
    forward: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    anchor: [f32; 4],
    screen: [f32; 4],
    depth: [f32; 4],
    time: [f32; 4],
    sky_top: [f32; 4],
    fog_color: [f32; 4],
    fog_range: [f32; 4],
    sunrise: [f32; 4],
    sun: [f32; 4],
    moon: [f32; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    ambient_up: [f32; 4],
    ambient_down: [f32; 4],
    map_ambient: [f32; 4],
    map_sky: [f32; 4],
    map_block: [f32; 4],
    cloud_color: [f32; 4],
    cloud_place: [f32; 4],
    flash: [f32; 4],
    water_tint: [f32; 4],
    water_fog: [f32; 4],
    water: [f32; 4],
    weather: [f32; 4],
    effects: [f32; 4],
    pub(super) past: [[f32; 4]; 4],
    pub(super) steady: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cascade {
    axes: [[f64; 3]; 3],
    center: [f64; 3],
    radius: f64,
}

#[derive(Clone, Copy)]
pub(super) enum Viewer {
    At([f64; 3]),
    Toward([f64; 3]),
}

impl Viewer {
    pub(super) fn facings(self, low: [f64; 3], high: [f64; 3]) -> u8 {
        let seen = |(axis, sign): (usize, f32)| match self {
            _ if sign == 0.0 => true,
            Self::At(eye) if sign > 0.0 => eye[axis] > low[axis],
            Self::At(eye) => eye[axis] < high[axis],
            Self::Toward(way) => way[axis] * f64::from(sign) > 0.0,
        };
        (0..).zip(FACINGS).fold(0, |mask, (index, facing)| {
            mask | u8::from(seen(facing)) << index
        })
    }
}

pub(super) struct Frame {
    pub(super) viewer: Viewer,
    pub(super) uniforms: Uniforms,
    pub(super) cascades: Option<[Cascade; CASCADES]>,
    pub(super) anchor: [f64; 3],
    pub(super) matrix: Matrix,
    pub(super) planes: [[f64; 4]; 6],
}

struct Daylight {
    direction: [f32; 3],
    color: [f32; 3],
    up: [f32; 3],
    down: [f32; 3],
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn scale(a: [f32; 3], factor: f32) -> [f32; 3] {
    a.map(|value| value * factor)
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn to_linear(color: [f32; 3]) -> [f32; 3] {
    color.map(|c| c * (c * (c * 0.305_306 + 0.682_171_1) + 0.012_522_878))
}

fn with(color: [f32; 3], w: f32) -> [f32; 4] {
    [color[0], color[1], color[2], w]
}

fn celestial(angle: f32, tilt: f32) -> [f32; 3] {
    [
        -angle.sin(),
        angle.cos() * tilt.cos(),
        angle.cos() * tilt.sin(),
    ]
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|col| {
        std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[col][k]).sum())
    })
}

fn invert(matrix: &Matrix) -> Matrix {
    let mut left = *matrix;
    let mut right: Matrix =
        std::array::from_fn(|col| std::array::from_fn(|row| f64::from(u8::from(col == row))));
    for pivot in 0..4 {
        let best = (pivot..4)
            .max_by(|a, b| left[*a][pivot].abs().total_cmp(&left[*b][pivot].abs()))
            .unwrap_or(pivot);
        left.swap(pivot, best);
        right.swap(pivot, best);
        let factor = 1.0 / left[pivot][pivot];
        left[pivot] = left[pivot].map(|value| value * factor);
        right[pivot] = right[pivot].map(|value| value * factor);
        for other in (0..4).filter(|other| *other != pivot) {
            let factor = left[other][pivot];
            for k in 0..4 {
                left[other][k] -= left[pivot][k] * factor;
                right[other][k] -= right[pivot][k] * factor;
            }
        }
    }
    right
}

pub(super) fn single(matrix: &Matrix) -> [[f32; 4]; 4] {
    matrix.map(|column| column.map(|value| value as f32))
}

fn cut_below(matrix: &mut Matrix, height: f64) {
    let inverse = invert(matrix);
    let slack = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]].map(|[x, y]| {
        let far: [f64; 4] =
            std::array::from_fn(|i| x * inverse[0][i] + y * inverse[1][i] + inverse[3][i]);
        let above = far[1] / far[3] - height;
        if above > 0.0 {
            1.0 / far[3] / above
        } else {
            f64::INFINITY
        }
    });
    let steepness = slack.into_iter().fold(f64::INFINITY, f64::min);
    let steepness = if steepness.is_finite() {
        steepness
    } else {
        1.0
    };
    for column in &mut *matrix {
        column[2] = column[3];
    }
    matrix[1][2] -= steepness;
    matrix[3][2] += steepness * height;
}

impl Cascade {
    fn new(light: [f64; 3], focus: [f64; 3], radius: f64) -> Self {
        let right = normalize(cross([0.0, 0.0, 1.0], light)).unwrap_or([1.0, 0.0, 0.0]);
        let axes = [right, cross(light, right), light];
        let grid = radius / 4.0;
        let snapped = axes.map(|axis| (dot(axis, focus) / grid).round() * grid);
        let center = std::array::from_fn(|i| {
            (0..3)
                .map(|axis| axes[axis][i] * snapped[axis])
                .sum::<f64>()
        });
        Self {
            axes,
            center,
            radius,
        }
    }

    pub(super) fn matrix(&self, anchor: [f64; 3]) -> [[f32; 4]; 4] {
        let offset = std::array::from_fn(|i| anchor[i] - self.center[i]);
        let [right, up, light] = self.axes;
        let depth = CASTER_REACH + self.radius * 1.5;
        let mut rows = [[0.0; 4]; 4];
        for i in 0..3 {
            rows[i] = [
                right[i] / self.radius,
                up[i] / self.radius,
                -light[i] / depth,
                0.0,
            ];
        }
        rows[3] = [
            dot(right, offset) / self.radius,
            dot(up, offset) / self.radius,
            (CASTER_REACH - dot(light, offset)) / depth,
            1.0,
        ];
        single(&rows)
    }

    pub(super) fn viewer(&self) -> Viewer {
        Viewer::Toward(self.axes[2])
    }

    pub(super) fn touches(&self, low: [f64; 3], high: [f64; 3]) -> bool {
        let middle: [f64; 3] = std::array::from_fn(|i| (low[i] + high[i]) * 0.5 - self.center[i]);
        let half: [f64; 3] = std::array::from_fn(|i| (high[i] - low[i]) * 0.5);
        self.axes.iter().enumerate().all(|(index, axis)| {
            let reach = dot(axis.map(f64::abs), half);
            let along = dot(*axis, middle);
            if index < 2 {
                along.abs() <= self.radius + reach
            } else {
                along >= -self.radius * 1.5 - reach && along <= CASTER_REACH + reach
            }
        })
    }

    fn texel(&self) -> f32 {
        (self.radius * 2.0 / f64::from(SHADOW_SIZE)) as f32
    }
}

fn daylight(view: &FrameGlobals, sun: [f32; 3], moon: [f32; 3]) -> Daylight {
    if view.dimension != Dimension::Overworld {
        let glow = to_linear(view.light.color(1.0, 0.0));
        let floor = to_linear(view.light.color(0.0, 0.0));
        let up: [f32; 3] = std::array::from_fn(|i| (glow[i] - floor[i]).max(0.0));
        return Daylight {
            direction: [0.0, 1.0, 0.0],
            color: [0.0; 3],
            up,
            down: scale(up, 0.5),
        };
    }
    let rain = view.rain.clamp(0.0, 1.0);
    let height = sun[1];
    let day = smoothstep(-0.12, 0.25, height);
    let warmth = smoothstep(0.0, 0.42, height);
    let sunlight = scale(
        mix(
            mix([1.0, 0.42, 0.13], [1.0, 0.93, 0.80], warmth),
            [0.92, 0.96, 1.0],
            rain,
        ),
        1.55 * smoothstep(-0.02, 0.16, height) * (1.0 - 0.9 * rain),
    );
    let full = 0.45 + 0.55 * (f32::from(view.moon_phase % 8) / 4.0 - 1.0).abs();
    let moonlight = scale(
        [0.085, 0.118, 0.205],
        smoothstep(0.02, 0.2, moon[1]) * full * (1.0 - 0.8 * rain),
    );
    let (toward, color) = if height > -0.02 {
        (sun, sunlight)
    } else {
        (moon, moonlight)
    };
    let lifted = [toward[0], toward[1].max(0.13), toward[2]].map(f64::from);
    let direction = normalize(lifted)
        .unwrap_or([0.0, 1.0, 0.0])
        .map(|v| v as f32);
    let zenith = to_linear(view.sky_color);
    let tone = mix([1.0; 3], scale(zenith, 1.0 / luma(zenith).max(1e-3)), 0.24);
    let bright = scale(mix(tone, [1.0; 3], rain), 0.47 * (1.0 - 0.35 * rain));
    let dark = scale(to_linear(view.light.color(1.0, 0.0)), 0.62);
    let dark = mix(dark, scale([0.62, 0.98, 1.75], luma(dark)), 0.6);
    let glow = scale(
        to_linear(std::array::from_fn(|i| view.sunrise_color[i])),
        view.sunrise_color[3] * 0.16,
    );
    let up = add(mix(dark, bright, day), glow);
    let bounce = scale(color, 0.10 * direction[1]);
    Daylight {
        direction,
        color,
        up,
        down: add(scale(up, 0.46), bounce),
    }
}

impl Frame {
    pub(super) fn new(
        view: &FrameGlobals,
        size: [u32; 2],
        step: u32,
        mirrored_at: Option<f64>,
    ) -> Self {
        let camera = &view.camera;
        let mut basis = camera.basis().unwrap_or(crate::camera::CameraBasis {
            right: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, -1.0],
            forward: [0.0, -1.0, 0.0],
        });
        let anchor = camera.eye.map(f64::floor);
        let mut eye: [f64; 3] = std::array::from_fn(|i| camera.eye[i] - anchor[i]);
        if let Some(level) = mirrored_at {
            eye[1] = 2.0 * (level - anchor[1]) - eye[1];
            basis.forward[1] = -basis.forward[1];
            basis.up = [-basis.up[0], basis.up[1], -basis.up[2]];
        }
        let [width, height] = size.map(|side| f64::from(side.max(1)));
        let aspect = width / height;
        let (near, far) = (view.near, view.far.max(view.near * 2.0));
        let tangent = view
            .ortho_half_height
            .unwrap_or_else(|| (camera.fov_y_deg.clamp(1.0, 170.0).to_radians() * 0.5).tan());
        let mut projection = [[0.0; 4]; 4];
        projection[0][0] = 1.0 / (tangent * aspect);
        projection[1][1] = 1.0 / tangent;
        if view.ortho_half_height.is_some() {
            projection[2][2] = 1.0 / (far - near);
            projection[3][2] = far / (far - near);
            projection[3][3] = 1.0;
        } else {
            projection[2][2] = near / (far - near);
            projection[3][2] = far * near / (far - near);
            projection[2][3] = -1.0;
        }
        let mut look = [[0.0; 4]; 4];
        for i in 0..3 {
            look[i] = [basis.right[i], basis.up[i], -basis.forward[i], 0.0];
        }
        look[3] = [
            -dot(basis.right, eye),
            -dot(basis.up, eye),
            dot(basis.forward, eye),
            1.0,
        ];
        let mut view_proj = multiply(&projection, &look);
        if let Some(level) = mirrored_at {
            cut_below(&mut view_proj, level - anchor[1]);
        }
        let matrix = view_proj;
        let [aside, upward] = steady::shift(step);
        let shift = [2.0 * aside / width, 2.0 * upward / height];
        for column in &mut view_proj {
            column[0] += shift[0] * column[3];
            column[1] += shift[1] * column[3];
        }
        let row = |index: usize| -> [f64; 4] { std::array::from_fn(|col| view_proj[col][index]) };
        let (x, y, z, w) = (row(0), row(1), row(2), row(3));
        let plane = |sign: f64, a: [f64; 4], b: [f64; 4]| -> [f64; 4] {
            std::array::from_fn(|i| b[i] + sign * a[i])
        };
        let planes = [
            plane(1.0, x, w),
            plane(-1.0, x, w),
            plane(1.0, y, w),
            plane(-1.0, y, w),
            z,
            plane(-1.0, z, w),
        ];

        let effects = view.effects;
        let overworld = view.dimension == Dimension::Overworld;
        let tilt = if effects.enabled { SKY_TILT } else { 0.0 };
        let sun = celestial(view.sun_angle, tilt);
        let moon = celestial(view.moon_angle, tilt);
        let day = daylight(view, sun, moon);
        let casts = effects.enabled && effects.shadows && overworld && luma(day.color) > 1e-4;
        let cascades = casts.then(|| {
            let light = day.direction.map(f64::from);
            let light = normalize(light).unwrap_or([0.0, 1.0, 0.0]);
            std::array::from_fn(|index| {
                let (focus, radius) = match view.ortho_half_height {
                    Some(half) => (
                        camera.target,
                        (half * 1.3).max(16.0) * [0.5, 1.0, 1.8, 3.2][index],
                    ),
                    None => {
                        let ahead = CASCADE_RADII[index] * CASCADE_SHIFT[index];
                        (
                            std::array::from_fn(|i| camera.eye[i] + basis.forward[i] * ahead),
                            CASCADE_RADII[index],
                        )
                    }
                };
                Cascade::new(light, focus, radius)
            })
        });

        let rain = view.rain.clamp(0.0, 1.0);
        let clear = 1.0 - rain;
        let time = view.time.max(0.0);
        let ticks = time * 20.0;
        let scroll = f64::from(CLOUD_BLOCKS_PER_SECOND) * time;
        let flag = |on: bool, value: f32| if on { value } else { 0.0 };
        let submerged = view.water_surface.is_some();
        let haze = match view.dimension {
            Dimension::Overworld => 0.0004 + 0.0034 * rain,
            Dimension::Nether => 0.0050,
            Dimension::End => 0.0010,
        };
        let axis = |v: [f64; 3], w: f64| [v[0] as f32, v[1] as f32, v[2] as f32, w as f32];
        let [flash, flash_x, flash_y] = view.end_flash;
        let uniforms = Uniforms {
            view_proj: single(&view_proj),
            inv_view_proj: single(&invert(&view_proj)),
            cascades: [[[0.0; 4]; 4]; CASCADES],
            cascade_texel: [0.0; 4],
            mirror: [[0.0; 4]; 4],
            mirror_place: [0.0; 4],
            camera: axis(eye, f64::from(u8::from(view.ortho_half_height.is_some()))),
            forward: axis(basis.forward, tangent),
            right: axis(basis.right, aspect),
            up: axis(basis.up, f64::from(u8::from(mirrored_at.is_some()))),
            anchor: axis(
                anchor.map(|value| value.rem_euclid(ANCHOR_SPAN)),
                SEA_LEVEL - anchor[1],
            ),
            screen: [
                width as f32,
                height as f32,
                (1.0 / width) as f32,
                (1.0 / height) as f32,
            ],
            depth: [near as f32, far as f32, view.sky_fog_end, tilt],
            time: [
                time as f32,
                flag(view.animate, 1.0),
                ((ticks % 24000.0) / 24000.0) as f32,
                (f64::from(step) * NOISE_TURN).fract() as f32,
            ],
            sky_top: with(
                view.sky_color,
                match view.dimension {
                    Dimension::Overworld => 0.0,
                    Dimension::Nether => 1.0,
                    Dimension::End => 2.0,
                },
            ),
            fog_color: with(
                if submerged {
                    view.water_fog_color
                } else {
                    view.fog_color
                },
                flag(submerged, 1.0),
            ),
            fog_range: view.fog,
            sunrise: view.sunrise_color,
            sun: with(sun, clear),
            moon: with(moon, clear),
            light_dir: with(day.direction, flag(casts, 1.0)),
            light_color: with(day.color, 0.42),
            ambient_up: with(day.up, view.light.brightness),
            ambient_down: with(day.down, 0.0),
            map_ambient: with(view.light.ambient, view.star_angle),
            map_sky: with(view.light.sky, view.star_brightness * clear),
            map_block: with(
                view.light.block_tint,
                flag(overworld && camera.eye[1] < SEA_LEVEL && !submerged, 1.0),
            ),
            cloud_color: [
                view.cloud_color[0],
                view.cloud_color[1],
                view.cloud_color[2],
                flag(overworld, view.cloud_color[3]),
            ],
            cloud_place: [
                (view.cloud_height - anchor[1]) as f32,
                (anchor[0] + scroll).rem_euclid(CLOUD_SPAN) as f32,
                (anchor[2] + 3.96).rem_euclid(CLOUD_SPAN) as f32,
                2048.0,
            ],
            flash: [
                flash,
                (-90.0 - flash_x).to_radians(),
                (180.0 - flash_y).to_radians(),
                f32::from(view.moon_phase % 8),
            ],
            water_tint: with(view.water_tint, 0.0),
            water_fog: with(
                view.water_fog_color,
                view.water_surface
                    .map_or(-1.0e6, |surface| (surface - anchor[1]) as f32),
            ),
            water: view.water.uniform(),
            weather: [rain, 0.0, flag(overworld, rain), haze],
            effects: [
                flag(effects.ambient_occlusion, 1.0),
                flag(effects.bloom, 0.055),
                flag(
                    effects.light_shafts && casts,
                    if submerged { 1.1 } else { 0.20 },
                ),
                0.0,
            ],
            past: single(&matrix),
            steady: [shift[0] as f32, shift[1] as f32, 1.0, 0.0],
        };
        let viewer = match view.ortho_half_height {
            Some(_) => Viewer::Toward(basis.forward.map(|part| -part)),
            None => Viewer::At(std::array::from_fn(|axis| eye[axis] + anchor[axis])),
        };
        Self {
            viewer,
            uniforms,
            cascades,
            anchor,
            matrix,
            planes,
        }
    }

    pub(super) fn use_cascades(&mut self, cascades: &[Cascade; CASCADES]) {
        let anchor = self.anchor;
        self.uniforms.cascades = cascades.map(|cascade| cascade.matrix(anchor));
        self.uniforms.cascade_texel = cascades.map(|cascade| cascade.texel());
    }

    pub(super) fn use_mirror(&mut self, mirror: &Self, level: f64) {
        self.uniforms.mirror = mirror.uniforms.view_proj;
        self.uniforms.mirror_place = [(level - self.anchor[1]) as f32, 1.0, 0.0, 0.0];
    }

    pub(super) fn sees(&self, low: [f64; 3], high: [f64; 3]) -> bool {
        self.planes.iter().all(|plane| {
            let corner: [f64; 3] = std::array::from_fn(|i| {
                (if plane[i] >= 0.0 { high[i] } else { low[i] }) - self.anchor[i]
            });
            plane[0] * corner[0] + plane[1] * corner[1] + plane[2] * corner[2] + plane[3] >= 0.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transform(matrix: &Matrix, p: [f64; 3]) -> [f64; 4] {
        std::array::from_fn(|row| {
            matrix[0][row] * p[0] + matrix[1][row] * p[1] + matrix[2][row] * p[2] + matrix[3][row]
        })
    }

    fn close(a: [f64; 3], b: [f64; 3], error: f64) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < error)
    }

    #[test]
    fn matrices_invert_and_use_reversed_depth() {
        let mut view = FrameGlobals {
            camera: Camera::look_at([10.5, 70.25, -3.0], [30.0, 60.0, 12.0], 70.0),
            ..FrameGlobals::default()
        };
        for half in [None, Some(40.0)] {
            view.ortho_half_height = half;
            let frame = Frame::new(&view, [1600, 900], 0, None);
            let widen = |m: [[f32; 4]; 4]| m.map(|column| column.map(f64::from));
            let matrix = widen(frame.uniforms.view_proj);
            let inverse = invert(&matrix);
            let basis = view.camera.basis().unwrap();
            let at = |distance: f64| -> [f64; 3] {
                std::array::from_fn(|i| {
                    view.camera.eye[i] - frame.anchor[i] + basis.forward[i] * distance
                })
            };
            let point = at(25.0);
            let clip = transform(&matrix, point);
            let depth = clip[2] / clip[3];
            assert!(depth > 0.0 && depth < 1.0);
            assert!(transform(&matrix, at(5.0))[2] / transform(&matrix, at(5.0))[3] > depth);
            let back = transform(&inverse, [0.0, 0.0, depth]);
            let back = std::array::from_fn(|i| back[i] / back[3]);
            assert!(close(back, point, 0.02), "{back:?} {point:?}");
            let world = |distance: f64| -> [f64; 3] {
                std::array::from_fn(|i| view.camera.eye[i] + basis.forward[i] * distance)
            };
            let box_at = |c: [f64; 3]| (c.map(|v| v - 1.0), c.map(|v| v + 1.0));
            let (low, high) = box_at(world(25.0));
            assert!(frame.sees(low, high));
            let (low, high) = box_at(world(-25.0));
            assert!(!frame.sees(low, high));
        }
    }

    #[test]
    fn mirrored_views_keep_what_is_above_the_water() {
        let mut view = FrameGlobals {
            camera: Camera::look_at([10.5, 70.25, -3.0], [30.0, 60.0, 12.0], 70.0),
            ..FrameGlobals::default()
        };
        let level = 62.875;
        for half in [None, Some(40.0)] {
            view.ortho_half_height = half;
            let frame = Frame::new(&view, [1600, 900], 0, None);
            let mirror = Frame::new(&view, [800, 450], 0, Some(level));
            let clip = |frame: &Frame, p: [f64; 3]| {
                let rel = std::array::from_fn(|i| p[i] - frame.anchor[i]);
                transform(&frame.uniforms.view_proj.map(|c| c.map(f64::from)), rel)
            };
            let on_water = [27.0, level, 10.0];
            let (seen, mirrored) = (clip(&frame, on_water), clip(&mirror, on_water));
            assert!((seen[0] / seen[3] - mirrored[0] / mirrored[3]).abs() < 1e-3);
            assert!((seen[1] / seen[3] + mirrored[1] / mirrored[3]).abs() < 1e-3);
            assert!((mirrored[2] / mirrored[3] - 1.0).abs() < 1e-3);
            for (height, inside) in [(64.0, true), (75.0, true), (62.0, false)] {
                let [_, _, z, w] = clip(&mirror, [40.0, height, 20.0]);
                assert_eq!(z >= 0.0 && z <= w, inside, "{height}");
            }
            let nearer = clip(&mirror, [40.0, 70.0, 20.0]);
            let farther = clip(&mirror, [80.0, 84.2, 51.0]);
            assert!(farther[2] >= 0.0 && nearer[2] / nearer[3] > 0.0);
            assert!(mirror.sees([30.0, 64.0, 10.0], [40.0, 80.0, 20.0]));
            assert!(!mirror.sees([30.0, 40.0, 10.0], [40.0, 60.0, 20.0]));
        }
    }

    #[test]
    fn cascades_keep_their_grid_and_find_casters() {
        let light = normalize([0.4, 0.8, 0.3]).unwrap();
        let first = Cascade::new(light, [100.0, 70.0, 100.0], 64.0);
        let moved = Cascade::new(light, [100.5, 70.0, 100.2], 64.0);
        assert_eq!(first, moved);
        let far = Cascade::new(light, [160.0, 70.0, 100.0], 64.0);
        assert_ne!(first, far);
        let matrix = first.matrix([96.0, 64.0, 96.0]);
        let clip = transform(&matrix.map(|c| c.map(f64::from)), [4.0, 6.0, 4.0]);
        assert!(clip[0].abs() < 0.3 && clip[1].abs() < 0.3 && clip[2] > 0.0 && clip[2] < 1.0);
        let above: [f64; 3] = std::array::from_fn(|i| [100.0, 70.0, 100.0][i] + light[i] * 200.0);
        assert!(first.touches(above.map(|v| v - 8.0), above.map(|v| v + 8.0)));
        assert!(!first.touches([300.0, 60.0, 300.0], [316.0, 80.0, 316.0]));
    }

    #[test]
    fn light_follows_the_time_of_day() {
        let light_at = |degrees: f32| {
            let angle = degrees.to_radians();
            let view = FrameGlobals {
                sun_angle: angle,
                moon_angle: angle + std::f32::consts::PI,
                light: Lightmap {
                    sky: if degrees.cos() > 0.0 {
                        [1.0; 3]
                    } else {
                        [0.12, 0.12, 0.24]
                    },
                    ..Lightmap::default()
                },
                ..FrameGlobals::default()
            };
            daylight(
                &view,
                celestial(view.sun_angle, SKY_TILT),
                celestial(view.moon_angle, SKY_TILT),
            )
        };
        let (noon, dusk, night) = (light_at(0.0), light_at(84.0), light_at(180.0));
        assert!(luma(noon.color) > luma(dusk.color) && luma(dusk.color) > luma(night.color));
        assert!(luma(night.color) > 0.0);
        assert!(dusk.color[0] / dusk.color[2] > noon.color[0] / noon.color[2]);
        assert!(luma(noon.up) > 3.0 * luma(night.up));
        assert!(night.direction[1] > 0.5);
        for light in [noon, dusk, night] {
            assert!(light.direction[1] >= 0.12);
        }
    }
}
