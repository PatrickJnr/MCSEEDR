use crate::camera::Camera;
use crate::mesh::ChunkMesh;
use crate::voxel::GpuChunkMesh;
use anyhow::{Context, Result, bail};
use mcseedr_core::{AtlasImage, DetailTexture};
use rayon::prelude::*;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub background: [u8; 3],
    pub fog_start: f64,
    pub fog_end: f64,
    pub near: f64,
    pub time: f32,
    pub animate: bool,
    pub chunk_settle: f32,
    pub cull_back: bool,
    pub sort_translucent: bool,
    pub underwater: bool,
    pub underwater_fog: [u8; 3],
    pub ambient_particle: [f32; 4],
    pub exposure: f32,
    pub lift: f32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            background: [135, 180, 235],
            fog_start: 140.0,
            fog_end: 460.0,
            near: 0.05,
            time: 0.0,
            animate: false,
            chunk_settle: 1.0,
            cull_back: false,
            sort_translucent: true,
            underwater: false,
            underwater_fog: [5, 5, 51],
            ambient_particle: [0.0; 4],
            exposure: 1.0,
            lift: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderResult {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub opaque_triangles: usize,
    pub translucent_triangles: usize,
}

#[derive(Clone, Copy)]
struct Projected {
    x: f32,
    y: f32,
    z: f32,
    color: [u8; 4],
    uv: [f32; 2],
    light: f32,
    glow: f32,
    anim: f32,
}

fn rotate_x_pivot_f64(p: [f64; 3], pivot: [f64; 3], a: f64) -> [f64; 3] {
    let d = [p[0] - pivot[0], p[1] - pivot[1], p[2] - pivot[2]];
    let s = a.sin();
    let c = a.cos();
    [
        pivot[0] + d[0],
        pivot[1] + d[1] * c - d[2] * s,
        pivot[2] + d[1] * s + d[2] * c,
    ]
}

fn rotate_y_pivot_f64(p: [f64; 3], pivot: [f64; 3], a: f64) -> [f64; 3] {
    let mut d = [p[0] - pivot[0], p[1] - pivot[1], p[2] - pivot[2]];
    let (s, c) = a.sin_cos();
    let x = d[0] * c + d[2] * s;
    let z = -d[0] * s + d[2] * c;
    d[0] = x;
    d[2] = z;
    [pivot[0] + d[0], pivot[1] + d[1], pivot[2] + d[2]]
}

fn rotate_z_pivot_f64(p: [f64; 3], pivot: [f64; 3], a: f64) -> [f64; 3] {
    let d = [p[0] - pivot[0], p[1] - pivot[1], p[2] - pivot[2]];
    let s = a.sin();
    let c = a.cos();
    [
        pivot[0] + d[0] * c - d[1] * s,
        pivot[1] + d[0] * s + d[1] * c,
        pivot[2] + d[2],
    ]
}

fn rotate_axis_pivot_f64(p: [f64; 3], pivot: [f64; 3], axis: [f64; 3], a: f64) -> [f64; 3] {
    let d = [p[0] - pivot[0], p[1] - pivot[1], p[2] - pivot[2]];
    let s = a.sin();
    let c = a.cos();
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let k = [axis[0] / len, axis[1] / len, axis[2] / len];
    let cross = [
        k[1] * d[2] - k[2] * d[1],
        k[2] * d[0] - k[0] * d[2],
        k[0] * d[1] - k[1] * d[0],
    ];
    let dot = k[0] * d[0] + k[1] * d[1] + k[2] * d[2];
    [
        pivot[0] + d[0] * c + cross[0] * s + k[0] * dot * (1.0 - c),
        pivot[1] + d[1] * c + cross[1] * s + k[1] * dot * (1.0 - c),
        pivot[2] + d[2] * c + cross[2] * s + k[2] * dot * (1.0 - c),
    ]
}

const PORTAL_COLORS: [[f32; 3]; 16] = [
    [0.022087, 0.098399, 0.110818],
    [0.011892, 0.095924, 0.089485],
    [0.027636, 0.101689, 0.100326],
    [0.046564, 0.109883, 0.114838],
    [0.064901, 0.117696, 0.097189],
    [0.063761, 0.086895, 0.123646],
    [0.084817, 0.111994, 0.166380],
    [0.097489, 0.154120, 0.091064],
    [0.106152, 0.131144, 0.195191],
    [0.097721, 0.110188, 0.187229],
    [0.133516, 0.138278, 0.148582],
    [0.070006, 0.243332, 0.235792],
    [0.196766, 0.142899, 0.214696],
    [0.047281, 0.315338, 0.321970],
    [0.204675, 0.390010, 0.302066],
    [0.080955, 0.314821, 0.661491],
];

#[derive(Clone, Copy)]
struct AtlasSampler<'a> {
    pixels: &'a [u8],
    width: u32,
    height: u32,
    cell: u32,
    tile_cols: u32,
    pad: u32,
    layer_tiles: [u16; 4],
    end_sky: Option<&'a DetailTexture>,
    fx: Option<&'a DetailTexture>,
}

fn detail_sample(texture: Option<&DetailTexture>, u: f32, v: f32) -> [f32; 4] {
    let Some(texture) = texture else {
        return [0.0, 0.0, 0.0, 1.0];
    };
    let width = texture.width as usize;
    let height = texture.height as usize;
    if width == 0 || height == 0 || texture.rgba.len() < width * height * 4 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let x = (u.rem_euclid(1.0) * width as f32).floor() as usize % width;
    let y = (v.rem_euclid(1.0) * height as f32).floor() as usize % height;
    let offset = (y * width + x) * 4;
    [
        texture.rgba[offset] as f32 / 255.0,
        texture.rgba[offset + 1] as f32 / 255.0,
        texture.rgba[offset + 2] as f32 / 255.0,
        texture.rgba[offset + 3] as f32 / 255.0,
    ]
}

impl AtlasSampler<'_> {
    fn tile_sample(&self, tile: u16, u: f32, v: f32) -> [f32; 4] {
        if tile == 0 || self.pixels.is_empty() || self.width == 0 || self.height == 0 {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let tx = (u.rem_euclid(1.0) * 16.0).floor() as u32;
        let ty = (v.rem_euclid(1.0) * 16.0).floor() as u32;
        let cols = self.tile_cols.max(1);
        let x = (tile as u32 % cols) * self.cell + self.pad + tx.min(15);
        let y = (tile as u32 / cols) * self.cell + self.pad + ty.min(15);
        if x >= self.width || y >= self.height {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let offset = (y as usize * self.width as usize + x as usize) * 4;
        let Some(texel) = self.pixels.get(offset..offset + 4) else {
            return [0.0, 0.0, 0.0, 1.0];
        };
        [
            texel[0] as f32 / 255.0,
            texel[1] as f32 / 255.0,
            texel[2] as f32 / 255.0,
            texel[3] as f32 / 255.0,
        ]
    }
}

#[allow(clippy::too_many_arguments)]
fn layer_color(
    atlas: &AtlasSampler<'_>,
    anim: f32,
    u: f32,
    v: f32,
    px: f32,
    py: f32,
    screen_width: f32,
    screen_height: f32,
    time: f32,
) -> [f32; 4] {
    let local_u = u.rem_euclid(1.0);
    let local_v = v.rem_euclid(1.0);
    if anim < 50.5 {
        let projected_x = px / screen_width.max(1.0);
        let projected_y = 1.0 - py / screen_height.max(1.0);
        let sky = detail_sample(atlas.end_sky, projected_x, projected_y);
        let mut color = [
            sky[0] * PORTAL_COLORS[0][0],
            sky[1] * PORTAL_COLORS[0][1],
            sky[2] * PORTAL_COLORS[0][2],
        ];
        let s = projected_x * 0.5 + 0.25;
        let t = projected_y * 0.5 + 0.25;
        for (index, palette) in PORTAL_COLORS.iter().enumerate() {
            let layer = (index + 1) as f32;
            let tx = s + 17.0 / layer;
            let ty = t + (2.0 + layer / 1.5) * (time * 1.5);
            let angle = ((layer * layer * 4321.0 + layer * 9.0) * 2.0).to_radians();
            let scale = (4.5 - layer / 4.0) * 2.0;
            let (sin, cos) = angle.sin_cos();
            let uv = [
                (scale * (tx * cos - ty * sin)).rem_euclid(1.0),
                (scale * (tx * sin + ty * cos)).rem_euclid(1.0),
            ];
            let tex = detail_sample(atlas.fx, uv[0], uv[1]);
            color[0] += tex[0] * palette[0];
            color[1] += tex[1] * palette[1];
            color[2] += tex[2] * palette[2];
        }
        return [color[0], color[1], color[2], 1.0];
    } else if anim < 51.5 {
        let uv = [
            (local_u * 2.0).rem_euclid(1.0),
            (local_v * 4.0 + time * 0.15).rem_euclid(1.0),
        ];
        let tex = atlas.tile_sample(atlas.layer_tiles[0], uv[0], uv[1]);
        return [
            tex[0] * 0.55 * 1.2,
            tex[1] * 0.3 * 1.2,
            tex[2] * 0.95 * 1.2,
            0.72,
        ];
    } else if anim < 52.5 {
        let uv = [
            local_u.rem_euclid(1.0),
            (local_v * 8.0 + time * 0.3).rem_euclid(1.0),
        ];
        let tex = atlas.tile_sample(atlas.layer_tiles[1], uv[0], uv[1]);
        return [
            tex[0] * 0.85 * 1.4,
            tex[1] * 0.93 * 1.4,
            tex[2] * 1.0 * 1.4,
            0.55,
        ];
    } else if anim < 53.5 {
        let uv = [
            (local_u * 1.5 + (time * 0.8 + local_v * 6.0).sin() * 0.03).rem_euclid(1.0),
            (local_v * 1.5 - time * 0.12).rem_euclid(1.0),
        ];
        let tex = atlas.tile_sample(atlas.layer_tiles[3], uv[0], uv[1]);
        let fade = (local_v * std::f32::consts::PI).sin() * 0.8;
        return [
            tex[0] * 0.55,
            tex[1] * 0.55,
            tex[2] * 0.55,
            (tex[3] * fade).clamp(0.0, 1.0),
        ];
    }
    let (sin, cos) = (time * 0.6).sin_cos();
    let rotated = [local_u * cos - local_v * sin, local_u * sin + local_v * cos];
    let uv = [
        (rotated[0] + time * 0.05).rem_euclid(1.0),
        rotated[1].rem_euclid(1.0),
    ];
    let tex = atlas.tile_sample(atlas.layer_tiles[2], uv[0], uv[1]);
    [
        tex[0] * 0.55 * 1.3,
        tex[1] * 0.9 * 1.3,
        tex[2] * 1.0 * 1.3,
        tex[3] * 0.7,
    ]
}

pub fn animated_atlas_pixels_at(
    image: &AtlasImage,
    base: &[u8],
    time: f32,
    animate: bool,
) -> Vec<u8> {
    image.animated_pixels(base, time, animate)
}

fn animated_atlas_pixels(image: &AtlasImage, base: &[u8], options: &RenderOptions) -> Vec<u8> {
    animated_atlas_pixels_at(image, base, options.time, options.animate)
}

#[derive(Clone, Copy)]
struct CameraVertex {
    cx: f64,
    cy: f64,
    cz: f64,
    color: [u8; 4],
    uv: [f32; 2],
    light: f32,
    glow: f32,
    anim: f32,
}

impl CameraVertex {
    const ZERO: Self = Self {
        cx: 0.0,
        cy: 0.0,
        cz: 0.0,
        color: [0; 4],
        uv: [0.0; 2],
        light: 0.0,
        glow: 0.0,
        anim: 0.0,
    };

    fn lerp(self, other: Self, t: f64) -> Self {
        let lt = t as f32;
        let mix = |a: f32, b: f32| a + (b - a) * lt;
        let channel = |a: u8, b: u8| {
            (a as f64 + (b as f64 - a as f64) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self {
            cx: self.cx + (other.cx - self.cx) * t,
            cy: self.cy + (other.cy - self.cy) * t,
            cz: self.cz + (other.cz - self.cz) * t,
            color: [
                channel(self.color[0], other.color[0]),
                channel(self.color[1], other.color[1]),
                channel(self.color[2], other.color[2]),
                channel(self.color[3], other.color[3]),
            ],
            uv: [mix(self.uv[0], other.uv[0]), mix(self.uv[1], other.uv[1])],
            light: mix(self.light, other.light),
            glow: mix(self.glow, other.glow),
            anim: mix(self.anim, other.anim),
        }
    }
}

fn clipped_triangles(
    triangle: &[CameraVertex; 3],
    near: f64,
    focal: f64,
    aspect: f64,
    width: usize,
    height: usize,
) -> Vec<(Projected, Projected, Projected)> {
    let mut poly: Vec<CameraVertex> = Vec::with_capacity(4);
    for index in 0..3 {
        let current = triangle[index];
        let next = triangle[(index + 1) % 3];
        let current_in = current.cz >= near;
        let next_in = next.cz >= near;
        if current_in {
            poly.push(current);
        }
        if current_in != next_in {
            let span = next.cz - current.cz;
            if span.abs() > 1e-12 {
                let t = (near - current.cz) / span;
                poly.push(current.lerp(next, t.clamp(0.0, 1.0)));
            }
        }
    }
    if poly.len() < 3 {
        return Vec::new();
    }
    let project = |vertex: &CameraVertex| -> Projected {
        let ndc_x = vertex.cx * focal / (aspect * vertex.cz);
        let ndc_y = vertex.cy * focal / vertex.cz;
        Projected {
            x: ((ndc_x * 0.5 + 0.5) * width as f64) as f32,
            y: ((1.0 - (ndc_y * 0.5 + 0.5)) * height as f64) as f32,
            z: vertex.cz as f32,
            color: vertex.color,
            uv: vertex.uv,
            light: vertex.light,
            glow: vertex.glow,
            anim: vertex.anim,
        }
    };
    let first = project(&poly[0]);
    let mut out = Vec::with_capacity(poly.len() - 2);
    for index in 1..poly.len() - 1 {
        out.push((first, project(&poly[index]), project(&poly[index + 1])));
    }
    out
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}

fn ambient_particle_hash(value: f32) -> f32 {
    ((value * 12.9898 + 4.1414).sin() * 43_758.547).rem_euclid(1.0)
}

fn ambient_smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments)]
fn draw_ambient_particles(
    rgb: &mut [u8],
    depth: &[f32],
    width: usize,
    height: usize,
    camera: &Camera,
    options: &RenderOptions,
    focal: f64,
    aspect: f64,
) {
    let Some(basis) = camera.basis() else {
        return;
    };
    let particle = options.ambient_particle;
    if particle[0] < 0.5 || width == 0 || height == 0 {
        return;
    }
    let kind = particle[2];
    let colour = if kind < 0.5 {
        [209.0f32, 204.0, 194.0]
    } else if kind < 1.5 {
        [230.0, 82.0, 102.0]
    } else if kind < 2.5 {
        [56.0, 173.0, 148.0]
    } else {
        [107.0, 107.0, 107.0]
    };
    let span = 12.0f32;
    let time = if options.animate { options.time } else { 0.0 };
    let fall = if kind > 0.5 { time * 0.35 } else { time * 0.05 };
    let opacity = (particle[1] * 20.0).clamp(0.3, 0.9);
    for index in 0..160 {
        let fi = index as f32;
        let r1 = ambient_particle_hash(fi + 1.3);
        let r2 = ambient_particle_hash(fi * 1.7 + 2.1);
        let r3 = ambient_particle_hash(fi * 2.3 + 3.7);
        let mut rel = [(r1 - 0.5) * span, (r2 - 0.5) * span, (r3 - 0.5) * span];
        rel[1] = ((rel[1] - fall * 0.08 + 0.5).rem_euclid(1.0) * span) - span * 0.5;
        rel[0] = ((rel[0] + time * 0.12 + 0.5).rem_euclid(1.0) * span) - span * 0.5;
        let rel = [rel[0] as f64, rel[1] as f64, rel[2] as f64];
        let cx = rel[0] * basis.right[0] + rel[1] * basis.right[1] + rel[2] * basis.right[2];
        let cy = rel[0] * basis.up[0] + rel[1] * basis.up[1] + rel[2] * basis.up[2];
        let cz = rel[0] * basis.forward[0] + rel[1] * basis.forward[1] + rel[2] * basis.forward[2];
        if cz <= 0.05 {
            continue;
        }
        let ndc_x = cx * focal / (aspect * cz);
        let ndc_y = cy * focal / cz;
        if ndc_x.abs() >= 1.0 || ndc_y.abs() >= 1.0 {
            continue;
        }
        let dist = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt() as f32;
        let radius = (0.028 / dist.max(1.0)).clamp(0.002, 0.036) * 2.0;
        let px = ((ndc_x * 0.5 + 0.5) * width as f64) as f32;
        let py = ((0.5 - ndc_y * 0.5) * height as f64) as f32;
        let radius_px = radius * height as f32 * 0.5;
        let x0 = ((px - radius_px).floor() as i32).max(0);
        let x1 = ((px + radius_px).ceil() as i32).min(width as i32 - 1);
        let y0 = ((py - radius_px).floor() as i32).max(0);
        let y1 = ((py + radius_px).ceil() as i32).min(height as i32 - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let pixel = y as usize * width + x as usize;
                if cz as f32 >= depth[pixel] {
                    continue;
                }
                let sample_x = (x as f32 + 0.5) / width as f32 * 2.0 - 1.0;
                let sample_y = 1.0 - (y as f32 + 0.5) / height as f32 * 2.0;
                let dvx = (sample_x as f64 - ndc_x) * aspect;
                let dvy = sample_y as f64 - ndc_y;
                let t = ((dvx * dvx + dvy * dvy).sqrt() as f32) / radius;
                let sprite = 1.0 - ambient_smoothstep(0.25, 1.0, t);
                if sprite <= 0.001 {
                    continue;
                }
                let alpha = sprite * opacity;
                let offset = pixel * 3;
                for channel in 0..3 {
                    let added = colour[channel] * alpha;
                    rgb[offset + channel] = (rgb[offset + channel] as f32 + added)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

fn mix(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn fog_color(color: [u8; 3], depth: f32, options: &RenderOptions, background: [u8; 3]) -> [u8; 3] {
    if options.fog_end <= options.fog_start {
        return color;
    }
    let mut t = ((depth as f64 - options.fog_start) / (options.fog_end - options.fog_start))
        .clamp(0.0, 1.0) as f32;
    let target = if options.underwater {
        t = (t * 1.8).clamp(0.0, 1.0);
        options.underwater_fog
    } else {
        background
    };
    [
        mix(color[0], target[0], t),
        mix(color[1], target[1], t),
        mix(color[2], target[2], t),
    ]
}

fn bayer4(x: usize, y: usize) -> f32 {
    const THRESHOLDS: [f32; 16] = [
        0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
    ];
    (THRESHOLDS[(y & 3) * 4 + (x & 3)] + 0.5) / 16.0
}

struct Target<'a> {
    width: usize,
    height: usize,
    rgb: &'a mut [u8],
    depth: &'a mut [f32],
    options: &'a RenderOptions,
    atlas: Option<AtlasSampler<'a>>,
}

impl Target<'_> {
    #[allow(clippy::too_many_arguments)]
    fn sample(
        &self,
        a: &Projected,
        b: &Projected,
        c: &Projected,
        w0: f32,
        w1: f32,
        w2: f32,
        px: f32,
        py: f32,
    ) -> Option<[u8; 4]> {
        let wa = w0 / a.z;
        let wb = w1 / b.z;
        let wc = w2 / c.z;
        let sum = wa + wb + wc;
        if sum <= 0.0 {
            return None;
        }
        let inv = 1.0 / sum;
        let (pa, pb, pc) = (wa * inv, wb * inv, wc * inv);
        let u = a.uv[0] * pa + b.uv[0] * pb + c.uv[0] * pc;
        let v = a.uv[1] * pa + b.uv[1] * pb + c.uv[1] * pc;
        let anim = a.anim * pa + b.anim * pb + c.anim * pc;
        if self.options.chunk_settle < 1.0 {
            let fade = (self.options.chunk_settle / 0.7).clamp(0.0, 1.0);
            if bayer4(px as usize, py as usize) > fade {
                return None;
            }
        }
        if anim > 49.5 {
            let atlas = self.atlas.as_ref()?;
            let color = layer_color(
                atlas,
                anim,
                u,
                v,
                px,
                py,
                self.width as f32,
                self.height as f32,
                self.options.time,
            );
            return Some([
                (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                (color[3].clamp(0.0, 1.0) * 255.0).round() as u8,
            ]);
        }
        let light = a.light * pa + b.light * pb + c.light * pc;
        let glow = a.glow * pa + b.glow * pb + c.glow * pc;
        let channel = |index: usize| {
            (a.color[index] as f32 * pa + b.color[index] as f32 * pb + c.color[index] as f32 * pc)
                / 255.0
        };
        let mut base = [channel(0), channel(1), channel(2)];
        let mut alpha = channel(3);
        if let Some(atlas) = self.atlas.as_ref() {
            let pixels = atlas.pixels;
            let width = atlas.width;
            let height = atlas.height;
            if pixels.is_empty() || width == 0 || height == 0 {
                return None;
            }
            let tx =
                ((u.clamp(0.0, 1.0) * width as f32) as i32).clamp(0, width as i32 - 1) as usize;
            let ty =
                ((v.clamp(0.0, 1.0) * height as f32) as i32).clamp(0, height as i32 - 1) as usize;
            let offset = (ty * width as usize + tx) * 4;
            let texel = pixels.get(offset..offset + 4)?;
            alpha *= texel[3] as f32 / 255.0;
            if alpha < 0.5 {
                return None;
            }
            base[0] *= texel[0] as f32 / 255.0;
            base[1] *= texel[1] as f32 / 255.0;
            base[2] *= texel[2] as f32 / 255.0;
        }
        let sky = light.clamp(0.0, 1.0);
        let glow = glow.clamp(0.0, 1.0);
        let ambient = 0.16 + 0.84 * sky;
        let warm = glow * glow * 0.16;
        let exposure = self.options.exposure.max(0.0);
        let lift = self.options.lift.max(0.0);
        let lit = [
            ((base[0] * (ambient + glow * 0.6) + warm) * exposure + lift).min(1.0),
            ((base[1] * (ambient + glow * 0.6) + 0.72 * warm) * exposure + lift).min(1.0),
            ((base[2] * (ambient + glow * 0.6) + 0.42 * warm) * exposure + lift).min(1.0),
        ];
        Some([
            (lit[0] * 255.0).round() as u8,
            (lit[1] * 255.0).round() as u8,
            (lit[2] * 255.0).round() as u8,
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ])
    }
    fn bounds(
        &self,
        a: &Projected,
        b: &Projected,
        c: &Projected,
    ) -> Option<(usize, usize, usize, usize)> {
        let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as i64;
        let max_x = a.x.max(b.x).max(c.x).ceil().min(self.width as f32) as i64;
        let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as i64;
        let max_y = a.y.max(b.y).max(c.y).ceil().min(self.height as f32) as i64;
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        Some((
            min_x as usize,
            max_x as usize,
            min_y as usize,
            max_y as usize,
        ))
    }

    fn raster_opaque(&mut self, a: &Projected, b: &Projected, c: &Projected) -> bool {
        let area = edge(a.x, a.y, b.x, b.y, c.x, c.y);
        if area.abs() < 1e-5 {
            return false;
        }
        let Some((min_x, max_x, min_y, max_y)) = self.bounds(a, b, c) else {
            return false;
        };
        for y in min_y..max_y {
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let px = x as f32 + 0.5;
                let w0 = edge(b.x, b.y, c.x, c.y, px, py) / area;
                let w1 = edge(c.x, c.y, a.x, a.y, px, py) / area;
                let w2 = edge(a.x, a.y, b.x, b.y, px, py) / area;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let inv_z = w0 / a.z + w1 / b.z + w2 / c.z;
                if inv_z <= 0.0 {
                    continue;
                }
                let z = 1.0 / inv_z;
                let index = y * self.width + x;
                if z < self.depth[index]
                    && let Some(color) = self.sample(a, b, c, w0, w1, w2, px, py)
                {
                    self.depth[index] = z;
                    let color = fog_color(
                        [color[0], color[1], color[2]],
                        z,
                        self.options,
                        self.options.background,
                    );
                    let offset = index * 3;
                    self.rgb[offset] = color[0];
                    self.rgb[offset + 1] = color[1];
                    self.rgb[offset + 2] = color[2];
                }
            }
        }
        true
    }

    fn raster_translucent(&mut self, a: &Projected, b: &Projected, c: &Projected) -> bool {
        let area = edge(a.x, a.y, b.x, b.y, c.x, c.y);
        if area.abs() < 1e-5 {
            return false;
        }
        let Some((min_x, max_x, min_y, max_y)) = self.bounds(a, b, c) else {
            return false;
        };
        for y in min_y..max_y {
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let px = x as f32 + 0.5;
                let w0 = edge(b.x, b.y, c.x, c.y, px, py) / area;
                let w1 = edge(c.x, c.y, a.x, a.y, px, py) / area;
                let w2 = edge(a.x, a.y, b.x, b.y, px, py) / area;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let inv_z = w0 / a.z + w1 / b.z + w2 / c.z;
                if inv_z <= 0.0 {
                    continue;
                }
                let z = 1.0 / inv_z;
                let index = y * self.width + x;
                if z < self.depth[index]
                    && let Some(color) = self.sample(a, b, c, w0, w1, w2, px, py)
                {
                    let alpha = color[3] as f32 / 255.0;
                    let color = fog_color(
                        [color[0], color[1], color[2]],
                        z,
                        self.options,
                        self.options.background,
                    );
                    let offset = index * 3;
                    self.rgb[offset] = mix(self.rgb[offset], color[0], alpha);
                    self.rgb[offset + 1] = mix(self.rgb[offset + 1], color[1], alpha);
                    self.rgb[offset + 2] = mix(self.rgb[offset + 2], color[2], alpha);
                }
            }
        }
        true
    }
}

pub fn render_meshes(
    meshes: &[ChunkMesh],
    camera: &Camera,
    width: usize,
    height: usize,
    options: &RenderOptions,
) -> RenderResult {
    let mut result = RenderResult {
        width,
        height,
        rgb: vec![0u8; width.saturating_mul(height).saturating_mul(3)],
        opaque_triangles: 0,
        translucent_triangles: 0,
    };
    if width == 0 || height == 0 || result.rgb.len() != width * height * 3 {
        result.rgb.clear();
        return result;
    }
    for pixel in result.rgb.as_chunks_mut::<3>().0 {
        pixel.copy_from_slice(&options.background);
    }
    let Some(basis) = camera.basis() else {
        return result;
    };
    let fov = camera.fov_y_deg.clamp(1.0, 179.0).to_radians();
    let focal = 1.0 / (fov * 0.5).tan();
    let aspect = width as f64 / height as f64;
    let near = options.near.max(1e-4);
    let to_camera = |world: [f64; 3], color: [u8; 4]| -> CameraVertex {
        let d = [
            world[0] - camera.eye[0],
            world[1] - camera.eye[1],
            world[2] - camera.eye[2],
        ];
        CameraVertex {
            cx: dot(d, basis.right),
            cy: dot(d, basis.up),
            cz: dot(d, basis.forward),
            color,
            uv: [0.5, 0.5],
            light: 1.0,
            glow: 0.0,
            anim: 0.0,
        }
    };

    let mut opaque = Vec::new();
    let mut translucent = Vec::new();
    for chunk in meshes {
        for (source, target) in [
            (&chunk.mesh.opaque, &mut opaque),
            (&chunk.mesh.translucent, &mut translucent),
        ] {
            target.reserve(source.len());
            for triangle in source.as_chunks::<3>().0 {
                let camera = [
                    to_camera(
                        [
                            chunk.origin[0] + triangle[0].position[0] as f64,
                            chunk.origin[1] + triangle[0].position[1] as f64,
                            chunk.origin[2] + triangle[0].position[2] as f64,
                        ],
                        triangle[0].color,
                    ),
                    to_camera(
                        [
                            chunk.origin[0] + triangle[1].position[0] as f64,
                            chunk.origin[1] + triangle[1].position[1] as f64,
                            chunk.origin[2] + triangle[1].position[2] as f64,
                        ],
                        triangle[1].color,
                    ),
                    to_camera(
                        [
                            chunk.origin[0] + triangle[2].position[0] as f64,
                            chunk.origin[1] + triangle[2].position[1] as f64,
                            chunk.origin[2] + triangle[2].position[2] as f64,
                        ],
                        triangle[2].color,
                    ),
                ];
                target.extend(clipped_triangles(
                    &camera, near, focal, aspect, width, height,
                ));
            }
        }
    }

    let mut depth = vec![f32::INFINITY; width * height];
    let mut target = Target {
        width,
        height,
        rgb: &mut result.rgb,
        depth: &mut depth,
        options,
        atlas: None,
    };
    for (a, b, c) in &opaque {
        if target.raster_opaque(a, b, c) {
            result.opaque_triangles += 1;
        }
    }
    if options.sort_translucent {
        translucent.sort_by(|left, right| {
            let lz = (left.0.z + left.1.z + left.2.z) / 3.0;
            let rz = (right.0.z + right.1.z + right.2.z) / 3.0;
            rz.partial_cmp(&lz).unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    for (a, b, c) in &translucent {
        if target.raster_translucent(a, b, c) {
            result.translucent_triangles += 1;
        }
    }
    draw_ambient_particles(
        &mut result.rgb,
        &depth,
        width,
        height,
        camera,
        options,
        focal,
        aspect,
    );
    result
}

pub fn render_gpu_meshes(
    meshes: &[GpuChunkMesh],
    camera: &Camera,
    width: usize,
    height: usize,
    options: &RenderOptions,
    atlas: Option<&AtlasImage>,
) -> RenderResult {
    let mut result = RenderResult {
        width,
        height,
        rgb: vec![0u8; width.saturating_mul(height).saturating_mul(3)],
        opaque_triangles: 0,
        translucent_triangles: 0,
    };
    if width == 0 || height == 0 || result.rgb.len() != width * height * 3 {
        result.rgb.clear();
        return result;
    }
    for pixel in result.rgb.as_chunks_mut::<3>().0 {
        pixel.copy_from_slice(&options.background);
    }
    let Some(basis) = camera.basis() else {
        return result;
    };
    let fov = camera.fov_y_deg.clamp(1.0, 179.0).to_radians();
    let focal = 1.0 / (fov * 0.5).tan();
    let aspect = width as f64 / height as f64;
    let near = options.near.max(1e-4);
    let to_camera = |world: [f64; 3],
                     local_y: f32,
                     vertex: &crate::mesh::Vertex,
                     origin: [f64; 3]|
     -> CameraVertex {
        let mut world = world;
        if options.chunk_settle < 1.0 {
            let settle = options.chunk_settle.clamp(0.0, 1.0) as f64;
            let ease = settle * settle * settle * (settle * (settle * 6.0 - 15.0) + 10.0);
            let dx = origin[0] + 8.0 - camera.eye[0];
            let dz = origin[2] + 8.0 - camera.eye[2];
            let dist = (dx * dx + dz * dz).sqrt();
            let near = 1.0 - smoothstep(20.0, 120.0, dist);
            let rise = 0.5 + (3.6 - 0.5) * near;
            world[1] -= (1.0 - ease) * rise;
        }
        if options.animate && vertex.anim_entity[0] > 0.5 {
            world = crate::entity_animation::apply_vertex_animation(
                world,
                origin,
                vertex,
                options.time as f64,
            );
        }
        if options.animate && vertex.anim_entity[0] <= 0.5 {
            let top = (local_y as f64).fract();
            let anim = vertex.anim;
            let t = options.time as f64;
            let age = t * 20.0;
            let pivot = [
                origin[0] + vertex.anim_pivot[0] as f64,
                origin[1] + vertex.anim_pivot[1] as f64,
                origin[2] + vertex.anim_pivot[2] as f64,
            ];
            let parent = [
                origin[0] + vertex.anim_parent[0] as f64,
                origin[1] + vertex.anim_parent[1] as f64,
                origin[2] + vertex.anim_parent[2] as f64,
            ];
            if anim > 26.9 && anim < 35.5 {
                let idx = anim - 27.0;
                let a = -(0.2 * (age * 0.3 + idx as f64).sin() + 0.4);
                world = rotate_x_pivot_f64(world, pivot, a);
            } else if anim > 35.5 && anim < 44.5 {
                let idx = anim - 36.0;
                let phase = idx as f64 * std::f64::consts::FRAC_PI_4;
                let axis = [-phase.sin(), 0.0, phase.cos()];
                let a = (age * 0.2).sin().abs() * std::f64::consts::FRAC_PI_4;
                world = rotate_axis_pivot_f64(world, pivot, axis, a);
            } else if anim > 25.5 && anim < 26.35 {
                let f = age * 7.448451 * 0.017453292;
                let sign = if anim >= 26.2 { 1.0 } else { -1.0 };
                let a = sign * f.cos() * 16.0 * 0.017453292;
                if (anim - 26.1).abs() < 0.05 || (anim - 26.3).abs() < 0.05 {
                    world = rotate_z_pivot_f64(world, parent, a);
                }
                world = rotate_z_pivot_f64(world, pivot, a);
            } else if anim > 26.35 && anim < 26.6 {
                let f = age * 7.448451 * 0.017453292;
                let a = (5.0 + (f * 2.0).cos() * 5.0) * 0.017453292;
                if anim > 26.45 {
                    world = rotate_x_pivot_f64(world, parent, a);
                }
                world = rotate_x_pivot_f64(world, pivot, a);
            }
            if anim > 0.5 && anim < 1.5 {
                world[0] += (t * 1.7 + world[0] * 0.45 + world[2] * 0.3).sin() * 0.075 * top;
                world[2] += (t * 1.3 + world[2] * 0.5 + world[0] * 0.25).cos() * 0.055 * top;
            } else if anim > 1.5 && anim < 3.5 {
                let crest = smoothstep(0.55, 0.8, top);
                world[1] += (t * 1.4 + world[0] * 0.7 + world[2] * 0.55).sin() * 0.035 * crest;
            } else if anim > 3.5 && anim < 4.5 {
                world[1] += (t * 1.6).sin() * 0.03;
            } else if anim > 4.5 && anim < 5.5 {
                world[1] += (t * 2.1).sin() * 0.022;
                world[2] += (t * 1.3).sin() * 0.012;
            } else if anim > 5.5 && anim < 7.5 {
                let phase = if anim > 6.5 {
                    std::f64::consts::PI
                } else {
                    0.0
                };
                let swing = (t * 5.6 + phase).sin();
                world[2] += swing * 0.13;
                world[1] += swing.max(0.0) * 0.07;
            } else if anim > 7.5 && anim < 8.5 {
                let squash = (t * 3.2).sin();
                world[1] += squash * 0.08 * top;
                world[0] += (t * 3.2).cos() * 0.035 * top;
                world[2] += squash * 0.035 * top;
            } else if anim > 8.5 && anim < 9.5 {
                world[0] += (t * 2.4 + world[2] * 0.8).sin() * 0.06 * top;
                world[2] += (t * 2.0 + world[0] * 0.7).cos() * 0.04 * top;
            } else if anim > 9.5 && anim < 10.5 {
                world[1] += (t * 4.2).sin() * 0.09 * top;
            } else if anim > 10.5 && anim < 11.5 {
                world[2] += (t * 3.0).sin() * 0.08 * top;
                world[1] += (t * 3.0).cos() * 0.03 * top;
            } else if anim > 11.5 && anim < 12.5 {
                world[0] += (t * 5.0).sin() * 0.06 * top;
                world[2] += (t * 5.0).cos() * 0.06 * top;
            } else if anim > 12.5 && anim < 13.5 {
                world[1] += (t * 3.6).sin() * 0.12 * top;
                world[0] += (t * 3.6).cos() * 0.04 * top;
            } else if anim > 13.5 && anim < 14.5 {
                world[2] += (t * 2.2).sin() * 0.06 * top;
                world[1] += (t * 2.2).cos() * 0.04 * top;
            } else if anim > 14.5 && anim < 15.5 {
                world[0] += (t * 4.5 + world[2] * 1.2).sin() * 0.06 * top;
                world[2] += (t * 4.5).cos() * 0.02 * top;
            } else if anim > 15.5 && anim < 16.5 {
                let swing = (t * 6.0 + world[0] * 2.2 + world[2] * 1.7).sin();
                world[2] += swing * 0.10 * top;
                world[1] += swing.max(0.0) * 0.04 * top;
            } else if anim > 16.5 && anim < 17.5 {
                let swing = (t * 2.2 + world[1] * 1.5).sin();
                world[0] += swing * 0.08 * top;
                world[2] += (t * 1.8 + world[0] * 0.6).cos() * 0.05 * top;
            } else if anim > 17.5 && anim < 18.5 {
                world[1] += (t * 2.6).sin() * 0.05 * top;
                world[0] += (t * 2.6).sin() * 0.03 * top;
            } else if anim > 18.5 && anim < 19.5 {
                world[1] += (t * 2.0).sin() * 0.10 * top;
                world[0] += (t * 2.0).cos() * 0.03 * top;
            } else if anim > 19.5 && anim < 20.5 {
                world[0] += (t * 2.8).sin() * 0.05 * top;
                world[2] += (t * 2.8).cos() * 0.04 * top;
            } else if anim > 20.5 && anim < 21.5 {
                let swing = (t * 3.4 + world[0] * 4.0).sin();
                world[2] += swing * 0.10 * top;
                world[1] += swing.max(0.0) * 0.04 * top;
            } else if anim > 21.5 && anim < 22.5 {
                let peek = 0.5 + 0.5 * (t * 2.0).sin();
                let f = (0.5 + peek) * std::f64::consts::PI;
                let lid = (1.0 - f.sin()) * 0.5;
                world[1] += lid;
                if peek > 0.3 {
                    let a = f.sin().powi(4) * std::f64::consts::PI * 0.125;
                    world = rotate_y_pivot_f64(world, [pivot[0], pivot[1] + lid, pivot[2]], a);
                }
            } else if anim > 22.5 && anim < 23.5 {
                let phase = if world[0] > 0.0 {
                    std::f64::consts::PI
                } else {
                    0.0
                };
                let swing = (t * 4.8 + phase).sin();
                world[2] += swing * 0.10 * top;
                world[1] += swing.max(0.0) * 0.04 * top;
            } else if anim > 23.5 && anim < 24.5 {
                world[1] -= 0.06;
                world[2] += (t * 1.5 + world[0] * 0.8).sin() * 0.015;
            }
        }
        let d = [
            world[0] - camera.eye[0],
            world[1] - camera.eye[1],
            world[2] - camera.eye[2],
        ];
        CameraVertex {
            cx: dot(d, basis.right),
            cy: dot(d, basis.up),
            cz: dot(d, basis.forward),
            color: vertex.color,
            uv: vertex.uv,
            light: vertex.light,
            glow: vertex.glow,
            anim: vertex.anim,
        }
    };
    let mut opaque = Vec::new();
    let mut translucent = Vec::new();
    for chunk in meshes {
        for (source, target) in [
            (&chunk.opaque, &mut opaque),
            (&chunk.translucent, &mut translucent),
        ] {
            target.reserve(source.indices.len() / 3);
            for triangle in source.indices.as_chunks::<3>().0 {
                let mut camera_triangle = [CameraVertex::ZERO; 3];
                let mut ok = true;
                for (slot, &index) in triangle.iter().enumerate() {
                    let Some(vertex) = source.vertices.get(index as usize) else {
                        ok = false;
                        break;
                    };
                    camera_triangle[slot] = to_camera(
                        [
                            chunk.origin[0] + vertex.position[0] as f64,
                            chunk.origin[1] + vertex.position[1] as f64,
                            chunk.origin[2] + vertex.position[2] as f64,
                        ],
                        vertex.position[1],
                        vertex,
                        chunk.origin,
                    );
                }
                if !ok {
                    continue;
                }
                for projected in
                    clipped_triangles(&camera_triangle, near, focal, aspect, width, height)
                {
                    if options.cull_back
                        && edge(
                            projected.0.x,
                            projected.0.y,
                            projected.1.x,
                            projected.1.y,
                            projected.2.x,
                            projected.2.y,
                        ) <= 0.0
                    {
                        continue;
                    }
                    target.push(projected);
                }
            }
        }
    }
    let mut depth = vec![f32::INFINITY; width * height];
    let animated_atlas = if options.animate {
        atlas.and_then(|image| {
            image
                .mip_levels
                .first()
                .filter(|pixels| !pixels.is_empty() && !image.animations.is_empty())
                .map(|base| animated_atlas_pixels(image, base, options))
        })
    } else {
        None
    };
    let atlas_sampler = atlas.and_then(|image| {
        let base = image
            .mip_levels
            .first()
            .filter(|pixels| !pixels.is_empty())?;
        Some(AtlasSampler {
            pixels: animated_atlas.as_deref().unwrap_or(base.as_slice()),
            width: image.width,
            height: image.height,
            cell: image.cell_size.max(1),
            tile_cols: image.tile_cols,
            pad: image.pad,
            layer_tiles: image.layer_tiles,
            end_sky: image.end_sky.as_ref(),
            fx: image.fx.as_ref(),
        })
    });
    let mut target = Target {
        width,
        height,
        rgb: &mut result.rgb,
        depth: &mut depth,
        options,
        atlas: atlas_sampler,
    };
    for (a, b, c) in &opaque {
        if target.raster_opaque(a, b, c) {
            result.opaque_triangles += 1;
        }
    }
    translucent.sort_by(|left, right| {
        let lz = (left.0.z + left.1.z + left.2.z) / 3.0;
        let rz = (right.0.z + right.1.z + right.2.z) / 3.0;
        rz.partial_cmp(&lz).unwrap_or(std::cmp::Ordering::Equal)
    });
    for (a, b, c) in &translucent {
        if target.raster_translucent(a, b, c) {
            result.translucent_triangles += 1;
        }
    }
    draw_ambient_particles(
        &mut result.rgb,
        &depth,
        width,
        height,
        camera,
        options,
        focal,
        aspect,
    );
    result
}

#[derive(Debug, Clone)]
pub struct RgbaRenderResult {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub opaque_triangles: usize,
    pub translucent_triangles: usize,
}

#[derive(Clone, Copy)]
struct FlatShade {
    gain: [f32; 3],
    bias: [f32; 3],
    alpha: f32,
    anim: f32,
}

fn flat_shade(a: &Projected, b: &Projected, c: &Projected, exposure: f32) -> Option<FlatShade> {
    if a.color != b.color
        || b.color != c.color
        || a.light != b.light
        || b.light != c.light
        || a.glow != b.glow
        || b.glow != c.glow
        || a.anim != b.anim
    {
        return None;
    }
    let sky = a.light.clamp(0.0, 1.0);
    let glow = a.glow.clamp(0.0, 1.0);
    let ambient = 0.16 + 0.84 * sky;
    let warm = glow * glow * 0.16;
    let exposure = exposure.max(0.0);
    let channel = (ambient + glow * 0.6) * exposure;
    let scale = 1.0 / 255.0;
    Some(FlatShade {
        gain: [
            a.color[0] as f32 * scale * channel * scale,
            a.color[1] as f32 * scale * channel * scale,
            a.color[2] as f32 * scale * channel * scale,
        ],
        bias: [
            warm * exposure,
            0.72 * warm * exposure,
            0.42 * warm * exposure,
        ],
        alpha: a.color[3] as f32 * scale,
        anim: a.anim,
    })
}

struct TargetAlpha<'a> {
    width: usize,
    height: usize,
    row_start: usize,
    row_end: usize,
    rgba: &'a mut [u8],
    depth: &'a mut [f32],
    options: &'a RenderOptions,
    atlas: Option<AtlasSampler<'a>>,
}

impl TargetAlpha<'_> {
    #[allow(clippy::too_many_arguments)]
    fn sample(
        &self,
        a: &Projected,
        b: &Projected,
        c: &Projected,
        w0: f32,
        w1: f32,
        w2: f32,
        za: f32,
        zb: f32,
        zc: f32,
        z: f32,
        flat: Option<FlatShade>,
        px: f32,
        py: f32,
        opaque: bool,
    ) -> Option<[u8; 4]> {
        let pa = w0 * za * z;
        let pb = w1 * zb * z;
        let pc = w2 * zc * z;
        let u = a.uv[0] * pa + b.uv[0] * pb + c.uv[0] * pc;
        let v = a.uv[1] * pa + b.uv[1] * pb + c.uv[1] * pc;
        let anim = match flat {
            Some(flat) => flat.anim,
            None => a.anim * pa + b.anim * pb + c.anim * pc,
        };
        if anim > 49.5 {
            let atlas = self.atlas.as_ref()?;
            let color = layer_color(
                atlas,
                anim,
                u,
                v,
                px,
                py,
                self.width as f32,
                self.height as f32,
                self.options.time,
            );
            return Some([
                (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                (color[3].clamp(0.0, 1.0) * 255.0).round() as u8,
            ]);
        }
        let atlas = self.atlas.as_ref()?;
        let pixels = atlas.pixels;
        let width = atlas.width;
        let height = atlas.height;
        let tx = ((u.clamp(0.0, 1.0) * width as f32) as i32).clamp(0, width as i32 - 1) as usize;
        let ty = ((v.clamp(0.0, 1.0) * height as f32) as i32).clamp(0, height as i32 - 1) as usize;
        let offset = (ty * width as usize + tx) * 4;
        let texel = pixels.get(offset..offset + 4)?;
        let texel_alpha = texel[3] as f32 / 255.0;
        if texel_alpha <= 0.0 {
            return None;
        }
        if let Some(flat) = flat {
            let alpha = if opaque {
                if texel_alpha < 0.5 {
                    return None;
                }
                1.0
            } else {
                flat.alpha * texel_alpha
            };
            return Some([
                ((texel[0] as f32 * flat.gain[0] + flat.bias[0]).clamp(0.0, 1.0) * 255.0).round()
                    as u8,
                ((texel[1] as f32 * flat.gain[1] + flat.bias[1]).clamp(0.0, 1.0) * 255.0).round()
                    as u8,
                ((texel[2] as f32 * flat.gain[2] + flat.bias[2]).clamp(0.0, 1.0) * 255.0).round()
                    as u8,
                (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            ]);
        }
        let light = a.light * pa + b.light * pb + c.light * pc;
        let glow = a.glow * pa + b.glow * pb + c.glow * pc;
        let mut base = [
            (a.color[0] as f32 * pa + b.color[0] as f32 * pb + c.color[0] as f32 * pc) / 255.0,
            (a.color[1] as f32 * pa + b.color[1] as f32 * pb + c.color[1] as f32 * pc) / 255.0,
            (a.color[2] as f32 * pa + b.color[2] as f32 * pb + c.color[2] as f32 * pc) / 255.0,
        ];
        let mut alpha =
            (a.color[3] as f32 * pa + b.color[3] as f32 * pb + c.color[3] as f32 * pc) / 255.0;
        if opaque {
            if texel_alpha < 0.5 {
                return None;
            }
            alpha = 1.0;
        } else {
            alpha *= texel_alpha;
        }
        base[0] *= texel[0] as f32 / 255.0;
        base[1] *= texel[1] as f32 / 255.0;
        base[2] *= texel[2] as f32 / 255.0;
        let sky = light.clamp(0.0, 1.0);
        let glow = glow.clamp(0.0, 1.0);
        let ambient = 0.16 + 0.84 * sky;
        let warm = glow * glow * 0.16;
        let exposure = self.options.exposure.max(0.0);
        let lit = [
            ((base[0] * (ambient + glow * 0.6) + warm) * exposure).clamp(0.0, 1.0),
            ((base[1] * (ambient + glow * 0.6) + 0.72 * warm) * exposure).clamp(0.0, 1.0),
            ((base[2] * (ambient + glow * 0.6) + 0.42 * warm) * exposure).clamp(0.0, 1.0),
        ];
        Some([
            (lit[0] * 255.0).round() as u8,
            (lit[1] * 255.0).round() as u8,
            (lit[2] * 255.0).round() as u8,
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ])
    }

    fn bounds(
        &self,
        a: &Projected,
        b: &Projected,
        c: &Projected,
    ) -> Option<(usize, usize, usize, usize)> {
        let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as i64;
        let max_x = a.x.max(b.x).max(c.x).ceil().min(self.width as f32) as i64;
        let min_y = (a.y.min(b.y).min(c.y).floor().max(0.0) as i64).max(self.row_start as i64);
        let max_y =
            (a.y.max(b.y).max(c.y).ceil().min(self.height as f32) as i64).min(self.row_end as i64);
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        Some((
            min_x as usize,
            max_x as usize,
            min_y as usize,
            max_y as usize,
        ))
    }

    fn raster_opaque(&mut self, a: &Projected, b: &Projected, c: &Projected) -> bool {
        let area = edge(a.x, a.y, b.x, b.y, c.x, c.y);
        if area.abs() < 1e-5 {
            return false;
        }
        let Some((min_x, max_x, min_y, max_y)) = self.bounds(a, b, c) else {
            return false;
        };
        let inv_area = 1.0 / area;
        let za = 1.0 / a.z;
        let zb = 1.0 / b.z;
        let zc = 1.0 / c.z;
        let d0 = c.y - b.y;
        let d1 = a.y - c.y;
        let d2 = b.y - a.y;
        let area_pos = area > 0.0;
        let flat = flat_shade(a, b, c, self.options.exposure);
        let start_x = min_x as f32 + 0.5;
        for y in min_y..max_y {
            let py = y as f32 + 0.5;
            let mut e0 = edge(b.x, b.y, c.x, c.y, start_x, py);
            let mut e1 = edge(c.x, c.y, a.x, a.y, start_x, py);
            let mut e2 = edge(a.x, a.y, b.x, b.y, start_x, py);
            for x in min_x..max_x {
                let inside = if area_pos {
                    e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
                } else {
                    e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
                };
                if inside {
                    let w0 = e0 * inv_area;
                    let w1 = e1 * inv_area;
                    let w2 = e2 * inv_area;
                    let inv_z = w0 * za + w1 * zb + w2 * zc;
                    if inv_z > 0.0 {
                        let z = 1.0 / inv_z;
                        let index = (y - self.row_start) * self.width + x;
                        let px = x as f32 + 0.5;
                        if z < self.depth[index]
                            && let Some(color) =
                                self.sample(a, b, c, w0, w1, w2, za, zb, zc, z, flat, px, py, true)
                        {
                            self.depth[index] = z;
                            let offset = index * 4;
                            self.rgba[offset] = color[0];
                            self.rgba[offset + 1] = color[1];
                            self.rgba[offset + 2] = color[2];
                            self.rgba[offset + 3] = 255;
                        }
                    }
                }
                e0 += d0;
                e1 += d1;
                e2 += d2;
            }
        }
        true
    }

    fn raster_translucent(&mut self, a: &Projected, b: &Projected, c: &Projected) -> bool {
        let area = edge(a.x, a.y, b.x, b.y, c.x, c.y);
        if area.abs() < 1e-5 {
            return false;
        }
        let Some((min_x, max_x, min_y, max_y)) = self.bounds(a, b, c) else {
            return false;
        };
        let inv_area = 1.0 / area;
        let za = 1.0 / a.z;
        let zb = 1.0 / b.z;
        let zc = 1.0 / c.z;
        let d0 = c.y - b.y;
        let d1 = a.y - c.y;
        let d2 = b.y - a.y;
        let area_pos = area > 0.0;
        let flat = flat_shade(a, b, c, self.options.exposure);
        let start_x = min_x as f32 + 0.5;
        for y in min_y..max_y {
            let py = y as f32 + 0.5;
            let mut e0 = edge(b.x, b.y, c.x, c.y, start_x, py);
            let mut e1 = edge(c.x, c.y, a.x, a.y, start_x, py);
            let mut e2 = edge(a.x, a.y, b.x, b.y, start_x, py);
            for x in min_x..max_x {
                let inside = if area_pos {
                    e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
                } else {
                    e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
                };
                if inside {
                    let w0 = e0 * inv_area;
                    let w1 = e1 * inv_area;
                    let w2 = e2 * inv_area;
                    let inv_z = w0 * za + w1 * zb + w2 * zc;
                    if inv_z > 0.0 {
                        let z = 1.0 / inv_z;
                        let index = (y - self.row_start) * self.width + x;
                        let px = x as f32 + 0.5;
                        if z < self.depth[index]
                            && let Some(color) =
                                self.sample(a, b, c, w0, w1, w2, za, zb, zc, z, flat, px, py, false)
                        {
                            let sa = color[3] as f32 / 255.0;
                            if sa <= 0.0 {
                                continue;
                            }
                            let offset = index * 4;
                            let da = self.rgba[offset + 3] as f32 / 255.0;
                            let out_a = sa + da * (1.0 - sa);
                            if out_a <= 0.0 {
                                continue;
                            }
                            for channel in 0..3 {
                                let src = color[channel] as f32;
                                let dst = self.rgba[offset + channel] as f32;
                                let out = (src * sa + dst * da * (1.0 - sa)) / out_a;
                                self.rgba[offset + channel] = out.round().clamp(0.0, 255.0) as u8;
                            }
                            self.rgba[offset + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
                e0 += d0;
                e1 += d1;
                e2 += d2;
            }
        }
        true
    }
}

pub fn render_gpu_meshes_rgba(
    meshes: &[GpuChunkMesh],
    camera: &Camera,
    width: usize,
    height: usize,
    options: &RenderOptions,
    atlas: Option<&AtlasImage>,
) -> RgbaRenderResult {
    render_gpu_meshes_rgba_with_atlas_pixels(meshes, camera, width, height, options, atlas, None)
}

#[allow(clippy::too_many_arguments)]
pub fn render_gpu_meshes_rgba_with_atlas_pixels(
    meshes: &[GpuChunkMesh],
    camera: &Camera,
    width: usize,
    height: usize,
    options: &RenderOptions,
    atlas: Option<&AtlasImage>,
    atlas_pixels: Option<&[u8]>,
) -> RgbaRenderResult {
    let mut result = RgbaRenderResult {
        width,
        height,
        rgba: vec![0u8; width.saturating_mul(height).saturating_mul(4)],
        opaque_triangles: 0,
        translucent_triangles: 0,
    };
    if width == 0 || height == 0 || result.rgba.len() != width * height * 4 {
        result.rgba.clear();
        return result;
    }
    let Some(basis) = camera.basis() else {
        return result;
    };
    let fov = camera.fov_y_deg.clamp(1.0, 179.0).to_radians();
    let focal = 1.0 / (fov * 0.5).tan();
    let aspect = width as f64 / height as f64;
    let near = options.near.max(1e-4);
    let to_camera =
        |world: [f64; 3], origin: [f64; 3], vertex: &crate::mesh::Vertex| -> CameraVertex {
            let world = if options.animate && vertex.anim_entity[0] > 0.5 {
                crate::entity_animation::apply_vertex_animation(
                    world,
                    origin,
                    vertex,
                    options.time as f64,
                )
            } else {
                world
            };
            let d = [
                world[0] - camera.eye[0],
                world[1] - camera.eye[1],
                world[2] - camera.eye[2],
            ];
            CameraVertex {
                cx: dot(d, basis.right),
                cy: dot(d, basis.up),
                cz: dot(d, basis.forward),
                color: vertex.color,
                uv: vertex.uv,
                light: vertex.light,
                glow: vertex.glow,
                anim: vertex.anim,
            }
        };
    let mut opaque = Vec::new();
    let mut translucent = Vec::new();
    for chunk in meshes {
        for (source, target) in [
            (&chunk.opaque, &mut opaque),
            (&chunk.translucent, &mut translucent),
        ] {
            target.reserve(source.indices.len() / 3);
            for triangle in source.indices.as_chunks::<3>().0 {
                let mut camera_triangle = [CameraVertex::ZERO; 3];
                let mut ok = true;
                for (slot, &index) in triangle.iter().enumerate() {
                    let Some(vertex) = source.vertices.get(index as usize) else {
                        ok = false;
                        break;
                    };
                    camera_triangle[slot] = to_camera(
                        [
                            chunk.origin[0] + vertex.position[0] as f64,
                            chunk.origin[1] + vertex.position[1] as f64,
                            chunk.origin[2] + vertex.position[2] as f64,
                        ],
                        chunk.origin,
                        vertex,
                    );
                }
                if !ok {
                    continue;
                }
                target.extend(clipped_triangles(
                    &camera_triangle,
                    near,
                    focal,
                    aspect,
                    width,
                    height,
                ));
            }
        }
    }
    let mut depth = vec![f32::INFINITY; width * height];
    let animated_atlas = if atlas_pixels.is_none() && options.animate {
        atlas.and_then(|image| {
            image
                .mip_levels
                .first()
                .filter(|pixels| !pixels.is_empty() && !image.animations.is_empty())
                .map(|base| animated_atlas_pixels(image, base, options))
        })
    } else {
        None
    };
    let atlas_sampler = atlas.and_then(|image| {
        let base = image
            .mip_levels
            .first()
            .filter(|pixels| !pixels.is_empty())?;
        Some(AtlasSampler {
            pixels: match atlas_pixels {
                Some(pixels) => pixels,
                None => animated_atlas.as_deref().unwrap_or(base.as_slice()),
            },
            width: image.width,
            height: image.height,
            cell: image.cell_size.max(1),
            tile_cols: image.tile_cols,
            pad: image.pad,
            layer_tiles: image.layer_tiles,
            end_sky: image.end_sky.as_ref(),
            fx: image.fx.as_ref(),
        })
    });
    translucent.sort_by(|left, right| {
        let lz = (left.0.z + left.1.z + left.2.z) / 3.0;
        let rz = (right.0.z + right.1.z + right.2.z) / 3.0;
        rz.partial_cmp(&lz).unwrap_or(std::cmp::Ordering::Equal)
    });
    let threads = rayon::current_num_threads().clamp(1, 8);
    let bands = if width >= 64 && height >= 64 && width * height >= 100_000 && threads > 1 {
        threads.min(height.div_ceil(48)).max(2)
    } else {
        1
    };
    if bands == 1 {
        let mut target = TargetAlpha {
            width,
            height,
            row_start: 0,
            row_end: height,
            rgba: &mut result.rgba,
            depth: &mut depth,
            options,
            atlas: atlas_sampler,
        };
        for (a, b, c) in &opaque {
            if target.raster_opaque(a, b, c) {
                result.opaque_triangles += 1;
            }
        }
        for (a, b, c) in &translucent {
            if target.raster_translucent(a, b, c) {
                result.translucent_triangles += 1;
            }
        }
    } else {
        let rows = height.div_ceil(bands);
        let opaque_ref = &opaque;
        let translucent_ref = &translucent;
        result
            .rgba
            .par_chunks_mut(rows * width * 4)
            .zip(depth.par_chunks_mut(rows * width))
            .enumerate()
            .for_each(|(band, (rgba_band, depth_band))| {
                let y0 = band * rows;
                let y1 = y0 + depth_band.len() / width;
                let mut target = TargetAlpha {
                    width,
                    height,
                    row_start: y0,
                    row_end: y1,
                    rgba: rgba_band,
                    depth: depth_band,
                    options,
                    atlas: atlas_sampler,
                };
                for (a, b, c) in opaque_ref {
                    target.raster_opaque(a, b, c);
                }
                for (a, b, c) in translucent_ref {
                    target.raster_translucent(a, b, c);
                }
            });
        let counted = |triangles: &[(Projected, Projected, Projected)]| {
            triangles
                .iter()
                .filter(|(a, b, c)| {
                    let area = edge(a.x, a.y, b.x, b.y, c.x, c.y);
                    if area.abs() < 1e-5 {
                        return false;
                    }
                    let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as i64;
                    let max_x = a.x.max(b.x).max(c.x).ceil().min(width as f32) as i64;
                    let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as i64;
                    let max_y = a.y.max(b.y).max(c.y).ceil().min(height as f32) as i64;
                    min_x < max_x && min_y < max_y
                })
                .count()
        };
        result.opaque_triangles = counted(&opaque);
        result.translucent_triangles = counted(&translucent);
    }
    result
}

pub fn write_png_rgba(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        bail!("pixel buffer has {} bytes, expected {expected}", rgba.len());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(rgba)?;
    Ok(())
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<()> {
    let expected = width as usize * height as usize * 3;
    if rgb.len() != expected {
        bail!("pixel buffer has {} bytes, expected {expected}", rgb.len());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(rgb)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::mesh_chunk;
    use mcseedr_core::{VoxelBlock, VoxelFluid, VoxelSource};
    use std::collections::HashMap;
    use std::io::Read;

    struct Cube {
        blocks: HashMap<(i32, i32, i32), VoxelBlock>,
    }

    impl Cube {
        fn new(x: i32, y: i32, z: i32) -> Self {
            let mut blocks = HashMap::new();
            blocks.insert(
                (x, y, z),
                VoxelBlock::untextured([140, 100, 70], true, true, VoxelFluid::None),
            );
            Self { blocks }
        }
    }

    impl VoxelSource for Cube {
        fn chunk_origin(&self) -> (i64, i64) {
            (0, 0)
        }

        fn min_y(&self) -> i32 {
            0
        }

        fn height(&self) -> i32 {
            16
        }

        fn voxel(&self, local_x: i32, y: i32, local_z: i32) -> Option<VoxelBlock> {
            self.blocks.get(&(local_x, y, local_z)).copied()
        }
    }

    #[test]
    fn renders_a_real_cube_mesh() {
        let source = Cube::new(8, 4, 8);
        let mesh = mesh_chunk(&source);
        let camera = Camera::look_at([13.0, 8.0, 13.0], [8.5, 4.5, 8.5], 55.0);
        let options = RenderOptions {
            fog_start: 1_000.0,
            fog_end: 2_000.0,
            ..RenderOptions::default()
        };
        let image = render_meshes(&[mesh], &camera, 160, 120, &options);
        assert_eq!(image.rgb.len(), 160 * 120 * 3);
        assert!(image.opaque_triangles > 0);
        let background = options.background;
        let changed = image
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|pixel| **pixel != background)
            .count();
        assert!(changed > 200, "only {changed} pixels changed");

        let path =
            std::env::temp_dir().join(format!("mcseedr-render-test-{}.png", std::process::id()));
        write_png(&path, 160, 120, &image.rgb).unwrap();
        let mut signature = [0u8; 8];
        File::open(&path)
            .unwrap()
            .read_exact(&mut signature)
            .unwrap();
        assert_eq!(signature, [137, 80, 78, 71, 13, 10, 26, 10]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn culls_everything_behind_the_camera() {
        let source = Cube::new(8, 4, 8);
        let mesh = mesh_chunk(&source);
        let camera = Camera::look_at([13.0, 8.0, 13.0], [30.0, 8.0, 30.0], 55.0);
        let options = RenderOptions::default();
        let image = render_meshes(&[mesh], &camera, 64, 64, &options);
        assert_eq!(image.opaque_triangles, 0);
        assert!(
            image
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .all(|pixel| *pixel == options.background)
        );
    }

    #[test]
    fn textured_gpu_mesh_samples_atlas_and_lighting() {
        use crate::voxel::{GpuChunkMesh, GpuMesh};
        use mcseedr_core::AtlasImage;
        let vertex = |x: f32, y: f32| crate::mesh::Vertex {
            position: [x, y, 1.0],
            color: [255, 255, 255, 255],
            uv: [0.25, 0.25],
            anim: 0.0,
            light: 0.0,
            glow: 1.0,
            anim_pivot: [0.0; 3],
            anim_parent: [0.0; 3],

            anim_entity: [0.0; 4],

            anim_params: [0.0; 4],
        };
        let mesh = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            opaque: GpuMesh {
                vertices: vec![vertex(0.0, 0.0), vertex(1.0, 0.0), vertex(1.0, 1.0)],
                indices: vec![0, 1, 2],
            },
            ..GpuChunkMesh::default()
        };
        let atlas = AtlasImage {
            id: 1,
            width: 2,
            height: 2,
            mip_levels: vec![vec![
                255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
            ]],
            tile_size: 1,
            cell_size: 1,
            tile_cols: 2,
            pad: 0,
            tile_count: 1,
            white_uv: [0.25, 0.25],
            source: "test".to_string(),
            texture_count: 1,
            entity_mask: [0; 4],
            animations: Vec::new(),
            layer_tiles: [0; 4],
            entity_tall_mask: [0; 4],
            equipment_mask: 0,
            end_sky: None,
            fx: None,
            clouds: None,
            celestial: None,
        };
        let camera = Camera::look_at([0.5, 0.5, 3.0], [0.5, 0.5, 1.0], 55.0);
        let options = RenderOptions {
            fog_start: 1_000.0,
            fog_end: 2_000.0,
            ..RenderOptions::default()
        };
        let image = render_gpu_meshes(&[mesh], &camera, 64, 64, &options, Some(&atlas));
        assert!(image.opaque_triangles > 0);
        assert!(image.rgb.as_chunks::<3>().0.iter().any(|pixel| {
            pixel[0] > 200 && (15..=45).contains(&pixel[1]) && (5..=35).contains(&pixel[2])
        }));
    }

    #[test]
    fn raster_selects_animated_frames_and_fx_layers() {
        use crate::mesh::Vertex;
        use crate::voxel::{GpuChunkMesh, GpuMesh};
        use mcseedr_core::{AtlasAnimation, DetailTexture};
        let vertex = |x: f32, y: f32, z: f32, anim: f32, uv: [f32; 2]| -> Vertex {
            Vertex {
                position: [x, y, z],
                color: [255, 255, 255, 255],
                uv,
                anim,
                light: 1.0,
                glow: 0.0,
                anim_pivot: [0.0; 3],
                anim_parent: [0.0; 3],

                anim_entity: [0.0; 4],

                anim_params: [0.0; 4],
            }
        };
        let mut pixels = vec![255u8; 32 * 32 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let offset = (y * 32 + x) * 4;
                pixels[offset] = 255;
                pixels[offset + 1] = 255;
                pixels[offset + 2] = 255;
                pixels[offset + 3] = 255;
            }
        }
        for y in 0..16 {
            for x in 16..32 {
                let offset = (y * 32 + x) * 4;
                pixels[offset] = 255;
                pixels[offset + 1] = 0;
                pixels[offset + 2] = 0;
                pixels[offset + 3] = 255;
            }
        }
        let green = [0u8, 255, 0, 255].repeat(16 * 16);
        let blue = [0u8, 0, 255, 255].repeat(16 * 16);
        let detail = DetailTexture {
            width: 1,
            height: 1,
            rgba: vec![200, 100, 50, 255],
        };
        let atlas = AtlasImage {
            id: 1,
            width: 32,
            height: 32,
            mip_levels: vec![pixels],
            tile_size: 16,
            cell_size: 16,
            tile_cols: 2,
            pad: 0,
            tile_count: 2,
            white_uv: [0.75, 0.25],
            source: "test".to_string(),
            texture_count: 2,
            entity_mask: [0; 4],
            animations: vec![AtlasAnimation {
                tile: 1,
                frames: vec![green, blue],
                frame_ms: vec![1000, 1000],
                interpolate: false,
                total_ms: 2000,
            }],
            layer_tiles: [2, 2, 2, 2],
            entity_tall_mask: [0; 4],
            equipment_mask: 0,
            end_sky: Some(detail.clone()),
            fx: Some(detail),
            clouds: None,
            celestial: None,
        };
        let quad = |anim: f32, uv: [[f32; 2]; 4]| GpuMesh {
            vertices: vec![
                vertex(0.0, 0.0, 1.0, anim, uv[0]),
                vertex(1.0, 0.0, 1.0, anim, uv[1]),
                vertex(1.0, 1.0, 1.0, anim, uv[2]),
                vertex(0.0, 1.0, 1.0, anim, uv[3]),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        };
        let uv = [[0.75, 0.25]; 4];
        let tile_mesh = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            opaque: quad(0.0, uv),
            ..GpuChunkMesh::default()
        };
        let camera = Camera::look_at([0.5, 0.5, 3.0], [0.5, 0.5, 1.0], 55.0);
        let options = |time: f32, animate: bool| RenderOptions {
            fog_start: 1_000.0,
            fog_end: 2_000.0,
            time,
            animate,
            ..RenderOptions::default()
        };
        let at = |rgb: &[u8]| {
            let offset = (32 * 64 + 32) * 3;
            [rgb[offset], rgb[offset + 1], rgb[offset + 2]]
        };
        let static_pixel = at(&render_gpu_meshes(
            std::slice::from_ref(&tile_mesh),
            &camera,
            64,
            64,
            &options(0.0, false),
            Some(&atlas),
        )
        .rgb);
        assert!(
            static_pixel[0] > 200 && static_pixel[1] < 50 && static_pixel[2] < 50,
            "{static_pixel:?}"
        );
        let first = at(&render_gpu_meshes(
            std::slice::from_ref(&tile_mesh),
            &camera,
            64,
            64,
            &options(0.0, true),
            Some(&atlas),
        )
        .rgb);
        assert!(
            first[1] > 200 && first[0] < 50 && first[2] < 50,
            "{first:?}"
        );
        let second = at(&render_gpu_meshes(
            std::slice::from_ref(&tile_mesh),
            &camera,
            64,
            64,
            &options(1.1, true),
            Some(&atlas),
        )
        .rgb);
        assert!(
            second[2] > 200 && second[0] < 50 && second[1] < 50,
            "{second:?}"
        );
        let local = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let layer_mesh = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            translucent: quad(51.0, local),
            ..GpuChunkMesh::default()
        };
        let layer_pixel = at(&render_gpu_meshes(
            &[layer_mesh],
            &camera,
            64,
            64,
            &options(0.0, false),
            Some(&atlas),
        )
        .rgb);
        assert!(
            layer_pixel[0] > 150 && layer_pixel[0] > layer_pixel[1] + 30 && layer_pixel[2] > 230,
            "{layer_pixel:?}"
        );
        let portal_mesh = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            translucent: quad(50.0, local),
            ..GpuChunkMesh::default()
        };
        let portal_pixel = at(&render_gpu_meshes(
            std::slice::from_ref(&portal_mesh),
            &camera,
            64,
            64,
            &options(0.0, true),
            Some(&atlas),
        )
        .rgb);
        assert_ne!(portal_pixel, layer_pixel);
        assert!(
            portal_pixel[2] > 120 && portal_pixel != [135, 180, 235],
            "{portal_pixel:?}"
        );
    }

    #[test]
    fn translucent_target_does_not_write_depth() {
        use crate::mesh::Vertex;
        use crate::voxel::{GpuChunkMesh, GpuMesh};
        let vertex = |position: [f32; 3], color: [u8; 4]| Vertex {
            position,
            color,
            uv: [0.25, 0.25],
            anim: 0.0,
            light: 1.0,
            glow: 0.0,
            anim_pivot: [0.0; 3],
            anim_parent: [0.0; 3],

            anim_entity: [0.0; 4],

            anim_params: [0.0; 4],
        };
        let far_red = [
            vertex([0.0, 0.3, -1.0], [255, 0, 0, 128]),
            vertex([-3.0, -3.0, -6.0], [255, 0, 0, 128]),
            vertex([3.0, -3.0, -6.0], [255, 0, 0, 128]),
        ];
        let near_blue = [
            vertex([-2.0, -2.0, -2.0], [0, 0, 255, 128]),
            vertex([2.0, -2.0, -2.0], [0, 0, 255, 128]),
            vertex([0.0, 2.0, -2.0], [0, 0, 255, 128]),
        ];
        let mut vertices = Vec::new();
        vertices.extend_from_slice(&far_red);
        vertices.extend_from_slice(&near_blue);
        let mesh = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            translucent: GpuMesh {
                vertices,
                indices: vec![0, 1, 2, 3, 4, 5],
            },
            ..GpuChunkMesh::default()
        };
        let atlas = AtlasImage {
            id: 1,
            width: 2,
            height: 2,
            mip_levels: vec![vec![
                255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            ]],
            tile_size: 1,
            cell_size: 1,
            tile_cols: 2,
            pad: 0,
            tile_count: 1,
            white_uv: [0.25, 0.25],
            source: "test".to_string(),
            texture_count: 1,
            entity_mask: [0; 4],
            animations: Vec::new(),
            layer_tiles: [0; 4],
            entity_tall_mask: [0; 4],
            equipment_mask: 0,
            end_sky: None,
            fx: None,
            clouds: None,
            celestial: None,
        };
        let camera = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 55.0);
        let options = RenderOptions {
            near: 0.05,
            ..RenderOptions::default()
        };
        let image = render_gpu_meshes_rgba(&[mesh], &camera, 64, 64, &options, Some(&atlas));
        let offset = (32 * 64 + 32) * 4;
        assert!(image.rgba[offset] > 40);
        assert!(image.rgba[offset + 2] > 120);
        assert!(image.rgba[offset + 3] > 150);
    }

    #[test]
    fn clips_triangles_across_the_near_plane() {
        use crate::mesh::{ChunkMesh, Mesh, Vertex};
        use crate::voxel::{GpuChunkMesh, GpuMesh};
        let positions = [
            [-10.0f32, -10.0, -0.2],
            [10.0, -10.0, -1.0],
            [0.0, 10.0, -1.0],
        ];
        let vertex = |position: [f32; 3]| Vertex {
            position,
            color: [255, 0, 0, 255],
            uv: [0.25, 0.25],
            anim: 0.0,
            light: 1.0,
            glow: 0.0,
            anim_pivot: [0.0; 3],
            anim_parent: [0.0; 3],

            anim_entity: [0.0; 4],

            anim_params: [0.0; 4],
        };
        let triangle: Vec<Vertex> = positions.into_iter().map(vertex).collect();
        let mesh = ChunkMesh {
            origin: [0.0, 0.0, 0.0],
            mesh: Mesh {
                opaque: triangle.clone(),
                translucent: Vec::new(),
            },
        };
        let camera = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 55.0);
        let options = RenderOptions {
            background: [0, 0, 0],
            fog_start: 1_000.0,
            fog_end: 2_000.0,
            near: 0.5,
            ..RenderOptions::default()
        };
        let cpu = render_meshes(&[mesh], &camera, 64, 64, &options);
        assert!(cpu.opaque_triangles > 0);
        let offset = (32 * 64 + 32) * 3;
        assert!(cpu.rgb[offset] > 200 && cpu.rgb[offset + 1] < 40);
        let gpu_mesh = GpuChunkMesh {
            origin: [0.0, 0.0, 0.0],
            opaque: GpuMesh {
                vertices: triangle,
                indices: vec![0, 1, 2],
            },
            ..GpuChunkMesh::default()
        };
        let atlas = AtlasImage {
            id: 1,
            width: 2,
            height: 2,
            mip_levels: vec![vec![
                255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            ]],
            tile_size: 1,
            cell_size: 1,
            tile_cols: 2,
            pad: 0,
            tile_count: 1,
            white_uv: [0.25, 0.25],
            source: "test".to_string(),
            texture_count: 1,
            entity_mask: [0; 4],
            animations: Vec::new(),
            layer_tiles: [0; 4],
            entity_tall_mask: [0; 4],
            equipment_mask: 0,
            end_sky: None,
            fx: None,
            clouds: None,
            celestial: None,
        };
        let gpu = render_gpu_meshes(
            std::slice::from_ref(&gpu_mesh),
            &camera,
            64,
            64,
            &options,
            Some(&atlas),
        );
        assert!(gpu.opaque_triangles > 0);
        assert!(gpu.rgb[offset] > 200 && gpu.rgb[offset + 1] < 40);
        let rgba = render_gpu_meshes_rgba(&[gpu_mesh], &camera, 64, 64, &options, Some(&atlas));
        assert!(rgba.opaque_triangles > 0);
        let rgba_offset = (32 * 64 + 32) * 4;
        assert!(rgba.rgba[rgba_offset] > 200 && rgba.rgba[rgba_offset + 3] > 200);
    }

    #[test]
    fn ambient_particles_draw_in_software_raster() {
        let camera = Camera::look_at([8.0, 8.0, 8.0], [8.0, 8.0, 9.0], 60.0);
        let base = RenderOptions {
            background: [0, 0, 0],
            animate: true,
            chunk_settle: 1.0,
            time: 2.5,
            ..RenderOptions::default()
        };
        let without = render_gpu_meshes(&[], &camera, 128, 128, &base, None);
        let with = render_gpu_meshes(
            &[],
            &camera,
            128,
            128,
            &RenderOptions {
                ambient_particle: [1.0, 0.025, 1.0, 0.0],
                ..base.clone()
            },
            None,
        );
        let lit = with
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|pixel| pixel[0] > 0)
            .count();
        let dark = without.rgb.iter().filter(|&&value| value > 0).count();
        assert_eq!(dark, 0);
        assert!(lit > 4, "expected ambient particles, got {lit} pixels");
    }

    #[test]
    fn underwater_fog_uses_configured_colour() {
        let options = RenderOptions {
            underwater: true,
            underwater_fog: [4, 31, 51],
            fog_start: 0.0,
            fog_end: 100.0,
            ..RenderOptions::default()
        };
        assert_eq!(RenderOptions::default().underwater_fog, [5, 5, 51]);
        assert_eq!(
            fog_color([200, 100, 50], 96.0, &options, [0, 0, 0]),
            [4, 31, 51]
        );
    }

    #[test]
    fn rejects_a_wrong_pixel_buffer() {
        let path = std::env::temp_dir().join("mcseedr-wrong-buffer.png");
        assert!(write_png(&path, 4, 4, &[0u8; 10]).is_err());
    }
    #[test]
    fn chunk_settle_rise_and_dither_fade_are_optional() {
        let source = Cube::new(8, 4, 8);
        let sources: [Option<&dyn VoxelSource>; 9] = [
            None,
            None,
            None,
            None,
            Some(&source),
            None,
            None,
            None,
            None,
        ];
        let mesh = crate::voxel::mesh_gpu_chunk(
            &sources,
            &crate::voxel::GpuMeshOptions {
                max_y: None,
                lod_step: 1,
                mapping: None,
                lighting: crate::voxel::LightingMode::Simple,
                entity_variant: 0,
                model_version: None,
                anim_time: None,
            },
        );
        let camera = Camera::look_at([13.0, 8.0, 13.0], [8.5, 4.5, 8.5], 55.0);
        let base = RenderOptions {
            fog_start: 1_000.0,
            fog_end: 2_000.0,
            ..RenderOptions::default()
        };
        let settled = render_gpu_meshes(std::slice::from_ref(&mesh), &camera, 128, 96, &base, None);
        let settling = RenderOptions {
            chunk_settle: 0.4,
            ..base
        };
        let partial = render_gpu_meshes(
            std::slice::from_ref(&mesh),
            &camera,
            128,
            96,
            &settling,
            None,
        );
        let changed = settled
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .zip(partial.rgb.as_chunks::<3>().0.iter())
            .filter(|(left, right)| left != right)
            .count();
        assert!(changed > 100, "only {changed} changed pixels");
        let background = base.background;
        let filled = settled
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|pixel| **pixel != background)
            .count();
        assert!(filled > 100);
    }
}
