use crate::camera::Camera;
use crate::mesh::ChunkMesh;
use crate::voxel::GpuChunkMesh;
use anyhow::{Context, Result, bail};
use mcseedr_core::AtlasImage;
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
    pub cull_back: bool,
    pub sort_translucent: bool,
    pub underwater: bool,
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
            cull_back: false,
            sort_translucent: true,
            underwater: false,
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
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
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
        [20, 56, 107]
    } else {
        background
    };
    [
        mix(color[0], target[0], t),
        mix(color[1], target[1], t),
        mix(color[2], target[2], t),
    ]
}

struct Target<'a> {
    width: usize,
    height: usize,
    rgb: &'a mut [u8],
    depth: &'a mut [f32],
    options: &'a RenderOptions,
    atlas: Option<(&'a [u8], u32, u32)>,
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
        let light = a.light * pa + b.light * pb + c.light * pc;
        let glow = a.glow * pa + b.glow * pb + c.glow * pc;
        let channel = |index: usize| {
            (a.color[index] as f32 * pa + b.color[index] as f32 * pb + c.color[index] as f32 * pc)
                / 255.0
        };
        let mut base = [channel(0), channel(1), channel(2)];
        let mut alpha = channel(3);
        if let Some((pixels, width, height)) = self.atlas {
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
                    && let Some(color) = self.sample(a, b, c, w0, w1, w2)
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
                    && let Some(color) = self.sample(a, b, c, w0, w1, w2)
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
    let project = |world: [f64; 3], color: [u8; 4]| -> Option<Projected> {
        let d = [
            world[0] - camera.eye[0],
            world[1] - camera.eye[1],
            world[2] - camera.eye[2],
        ];
        let cx = dot(d, basis.right);
        let cy = dot(d, basis.up);
        let cz = dot(d, basis.forward);
        if cz <= near {
            return None;
        }
        let ndc_x = cx * focal / (aspect * cz);
        let ndc_y = cy * focal / cz;
        let sx = ((ndc_x * 0.5 + 0.5) * width as f64) as f32;
        let sy = ((1.0 - (ndc_y * 0.5 + 0.5)) * height as f64) as f32;
        Some(Projected {
            x: sx,
            y: sy,
            z: cz as f32,
            color,
            uv: [0.5, 0.5],
            light: 1.0,
            glow: 0.0,
        })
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
                let projected: Option<Vec<Projected>> = triangle
                    .iter()
                    .map(|vertex| {
                        project(
                            [
                                chunk.origin[0] + vertex.position[0] as f64,
                                chunk.origin[1] + vertex.position[1] as f64,
                                chunk.origin[2] + vertex.position[2] as f64,
                            ],
                            vertex.color,
                        )
                    })
                    .collect();
                let Some(projected) = projected else { continue };
                target.push((projected[0], projected[1], projected[2]));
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
    let project =
        |world: [f64; 3], local_y: f32, vertex: &crate::mesh::Vertex| -> Option<Projected> {
            let mut world = world;
            if options.animate {
                let top = (local_y as f64).fract();
                let anim = vertex.anim;
                let t = options.time as f64;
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
                    world[1] += (t * 2.4).sin() * 0.06 * top;
                    world[0] += (t * 2.4).cos() * 0.03 * top;
                    world[2] += (t * 2.4).sin() * 0.03 * top;
                } else if anim > 22.5 && anim < 23.5 {
                    let phase = if world[0] > 0.0 {
                        std::f64::consts::PI
                    } else {
                        0.0
                    };
                    let swing = (t * 4.8 + phase).sin();
                    world[2] += swing * 0.10 * top;
                    world[1] += swing.max(0.0) * 0.04 * top;
                }
            }
            let d = [
                world[0] - camera.eye[0],
                world[1] - camera.eye[1],
                world[2] - camera.eye[2],
            ];
            let cx = dot(d, basis.right);
            let cy = dot(d, basis.up);
            let cz = dot(d, basis.forward);
            if cz <= near {
                return None;
            }
            let ndc_x = cx * focal / (aspect * cz);
            let ndc_y = cy * focal / cz;
            let sx = ((ndc_x * 0.5 + 0.5) * width as f64) as f32;
            let sy = ((1.0 - (ndc_y * 0.5 + 0.5)) * height as f64) as f32;
            Some(Projected {
                x: sx,
                y: sy,
                z: cz as f32,
                color: vertex.color,
                uv: vertex.uv,
                light: vertex.light,
                glow: vertex.glow,
            })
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
                let mut projected = [None; 3];
                let mut ok = true;
                for (slot, &index) in triangle.iter().enumerate() {
                    let Some(vertex) = source.vertices.get(index as usize) else {
                        ok = false;
                        break;
                    };
                    projected[slot] = project(
                        [
                            chunk.origin[0] + vertex.position[0] as f64,
                            chunk.origin[1] + vertex.position[1] as f64,
                            chunk.origin[2] + vertex.position[2] as f64,
                        ],
                        vertex.position[1],
                        vertex,
                    );
                    if projected[slot].is_none() {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                if let [Some(a), Some(b), Some(c)] = projected {
                    if options.cull_back && edge(a.x, a.y, b.x, b.y, c.x, c.y) <= 0.0 {
                        continue;
                    }
                    target.push((a, b, c));
                }
            }
        }
    }
    let mut depth = vec![f32::INFINITY; width * height];
    let atlas_pixels = atlas.and_then(|image| {
        image
            .mip_levels
            .first()
            .filter(|pixels| !pixels.is_empty())
            .map(|pixels| (pixels.as_slice(), image.width, image.height))
    });
    let mut target = Target {
        width,
        height,
        rgb: &mut result.rgb,
        depth: &mut depth,
        options,
        atlas: atlas_pixels,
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

struct TargetAlpha<'a> {
    width: usize,
    height: usize,
    rgba: &'a mut [u8],
    depth: &'a mut [f32],
    options: &'a RenderOptions,
    atlas: Option<(&'a [u8], u32, u32)>,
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
        opaque: bool,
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
        let light = a.light * pa + b.light * pb + c.light * pc;
        let glow = a.glow * pa + b.glow * pb + c.glow * pc;
        let channel = |index: usize| {
            (a.color[index] as f32 * pa + b.color[index] as f32 * pb + c.color[index] as f32 * pc)
                / 255.0
        };
        let mut base = [channel(0), channel(1), channel(2)];
        let mut alpha = channel(3);
        if let Some((pixels, width, height)) = self.atlas {
            if pixels.is_empty() || width == 0 || height == 0 {
                return None;
            }
            let tx =
                ((u.clamp(0.0, 1.0) * width as f32) as i32).clamp(0, width as i32 - 1) as usize;
            let ty =
                ((v.clamp(0.0, 1.0) * height as f32) as i32).clamp(0, height as i32 - 1) as usize;
            let offset = (ty * width as usize + tx) * 4;
            let texel = pixels.get(offset..offset + 4)?;
            let texel_alpha = texel[3] as f32 / 255.0;
            if texel_alpha <= 0.0 {
                return None;
            }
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
        } else {
            return None;
        }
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
                    && let Some(color) = self.sample(a, b, c, w0, w1, w2, true)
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
                    && let Some(color) = self.sample(a, b, c, w0, w1, w2, false)
                {
                    let sa = color[3] as f32 / 255.0;
                    if sa <= 0.0 {
                        continue;
                    }
                    self.depth[index] = z;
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
    let project = |world: [f64; 3], vertex: &crate::mesh::Vertex| -> Option<Projected> {
        let d = [
            world[0] - camera.eye[0],
            world[1] - camera.eye[1],
            world[2] - camera.eye[2],
        ];
        let cx = dot(d, basis.right);
        let cy = dot(d, basis.up);
        let cz = dot(d, basis.forward);
        if cz <= near {
            return None;
        }
        let ndc_x = cx * focal / (aspect * cz);
        let ndc_y = cy * focal / cz;
        let sx = ((ndc_x * 0.5 + 0.5) * width as f64) as f32;
        let sy = ((1.0 - (ndc_y * 0.5 + 0.5)) * height as f64) as f32;
        Some(Projected {
            x: sx,
            y: sy,
            z: cz as f32,
            color: vertex.color,
            uv: vertex.uv,
            light: vertex.light,
            glow: vertex.glow,
        })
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
                let mut projected = [None; 3];
                let mut ok = true;
                for (slot, &index) in triangle.iter().enumerate() {
                    let Some(vertex) = source.vertices.get(index as usize) else {
                        ok = false;
                        break;
                    };
                    projected[slot] = project(
                        [
                            chunk.origin[0] + vertex.position[0] as f64,
                            chunk.origin[1] + vertex.position[1] as f64,
                            chunk.origin[2] + vertex.position[2] as f64,
                        ],
                        vertex,
                    );
                    if projected[slot].is_none() {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                if let [Some(a), Some(b), Some(c)] = projected {
                    target.push((a, b, c));
                }
            }
        }
    }
    let mut depth = vec![f32::INFINITY; width * height];
    let atlas_pixels = atlas.and_then(|image| {
        image
            .mip_levels
            .first()
            .filter(|pixels| !pixels.is_empty())
            .map(|pixels| (pixels.as_slice(), image.width, image.height))
    });
    let mut target = TargetAlpha {
        width,
        height,
        rgba: &mut result.rgba,
        depth: &mut depth,
        options,
        atlas: atlas_pixels,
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
            pad: 0,
            tile_count: 1,
            white_uv: [0.25, 0.25],
            source: "test".to_string(),
            texture_count: 1,
            entity_mask: 0,
            animations: Vec::new(),
            entity_tall_mask: 0,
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
    fn rejects_a_wrong_pixel_buffer() {
        let path = std::env::temp_dir().join("mcseedr-wrong-buffer.png");
        assert!(write_png(&path, 4, 4, &[0u8; 10]).is_err());
    }
}
