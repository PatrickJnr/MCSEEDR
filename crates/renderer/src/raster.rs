use crate::camera::{Camera, CameraBasis};
use crate::entity_animation::animated_position;
use crate::light::Lightmap;
use crate::mesh::Vertex;
use crate::voxel::{GpuChunkMesh, GpuMesh};
use anyhow::{Context, Result, bail};
use mcseedr_core::{AtlasImage, AtlasMapping, DetailTexture};
use rayon::prelude::*;
use std::borrow::Cow;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

const NEAR: f32 = 0.05;
const BAND_ROWS: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fog {
    pub color: [u8; 3],
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub background: [u8; 3],
    pub fog: Option<Fog>,
    pub time: f32,
    pub animate: bool,
    pub light: Lightmap,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            background: [135, 180, 235],
            fog: None,
            time: 0.0,
            animate: false,
            light: Lightmap::default(),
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

#[derive(Debug, Clone)]
pub struct RgbaRenderResult {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub opaque_triangles: usize,
    pub translucent_triangles: usize,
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

struct AtlasSampler<'a> {
    image: &'a AtlasImage,
    mapping: AtlasMapping,
    pixels: Cow<'a, [u8]>,
}

fn unit_texel(pixels: &[u8], offset: usize) -> Option<[f32; 4]> {
    let texel = pixels.get(offset..offset + 4)?;
    Some(std::array::from_fn(|index| f32::from(texel[index]) / 255.0))
}

fn detail_sample(texture: Option<&DetailTexture>, u: f32, v: f32) -> [f32; 4] {
    texture
        .and_then(|texture| {
            let (width, height) = (texture.width as usize, texture.height as usize);
            let x = ((u.rem_euclid(1.0) * width as f32) as usize).min(width.checked_sub(1)?);
            let y = ((v.rem_euclid(1.0) * height as f32) as usize).min(height.checked_sub(1)?);
            unit_texel(&texture.rgba, (y * width + x) * 4)
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0])
}

impl<'a> AtlasSampler<'a> {
    fn new(
        image: &'a AtlasImage,
        pixels: Option<&'a [u8]>,
        options: &RenderOptions,
    ) -> Option<Self> {
        let base = image.mip_levels.first()?.as_slice();
        let pixels = match pixels {
            Some(pixels) => Cow::Borrowed(pixels),
            None if options.animate && !image.animations.is_empty() => {
                Cow::Owned(image.animated_pixels(base, options.time, true))
            }
            None => Cow::Borrowed(base),
        };
        (!pixels.is_empty()).then(|| Self {
            image,
            mapping: image.mapping(),
            pixels,
        })
    }

    fn texel(&self, u: f32, v: f32) -> Option<[f32; 4]> {
        let (width, height) = (self.image.width as usize, self.image.height as usize);
        let x = ((u.max(0.0) * width as f32) as usize).min(width.checked_sub(1)?);
        let y = ((v.max(0.0) * height as f32) as usize).min(height.checked_sub(1)?);
        unit_texel(&self.pixels, (y * width + x) * 4)
    }

    fn portal(&self, [x, y]: [f32; 2], layers: usize, time: f32) -> [f32; 4] {
        let day = time * 20.0 / 24000.0 % 1.0;
        let sky = detail_sample(self.image.end_sky.as_ref(), x, y);
        let mut color: [f32; 3] = std::array::from_fn(|index| sky[index] * PORTAL_COLORS[0][index]);
        for (index, palette) in PORTAL_COLORS.iter().enumerate().take(layers) {
            let layer = (index + 1) as f32;
            let s = x * 0.5 + 0.25 + 17.0 / layer;
            let t = y * 0.5 + 0.25 + (2.0 + layer / 1.5) * (day * 1.5);
            let (sin, cos) = ((layer * layer * 4321.0 + layer * 9.0) * 2.0)
                .to_radians()
                .sin_cos();
            let scale = (4.5 - layer / 4.0) * 2.0;
            let texel = detail_sample(
                self.image.end_portal.as_ref(),
                scale * (s * cos - t * sin),
                scale * (s * sin + t * cos),
            );
            for channel in 0..3 {
                color[channel] += texel[channel] * palette[channel];
            }
        }
        [color[0], color[1], color[2], 1.0]
    }
}

#[derive(Clone, Copy, Default)]
struct Corner {
    at: [f32; 3],
    values: [f32; 6],
}

impl Corner {
    fn toward(&self, other: &Self, t: f32) -> Self {
        Self {
            at: std::array::from_fn(|i| self.at[i] + (other.at[i] - self.at[i]) * t),
            values: std::array::from_fn(|i| {
                self.values[i] + (other.values[i] - self.values[i]) * t
            }),
        }
    }
}

struct Triangle {
    points: [[f64; 2]; 3],
    depth: [f32; 3],
    values: [[f32; 6]; 3],
    area: f64,
    columns: [usize; 2],
    rows: [usize; 2],
    distance: f32,
    layer: f32,
}

fn edge(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])
}

struct View {
    eye: [f64; 3],
    basis: CameraBasis,
    focal: f32,
    width: usize,
    height: usize,
}

impl View {
    fn new(camera: &Camera, width: usize, height: usize) -> Option<Self> {
        let half = camera.fov_y_deg.clamp(1.0, 179.0).to_radians() * 0.5;
        let focal = (height as f64 * 0.5 / half.tan()) as f32;
        Some(Self {
            eye: camera.eye,
            basis: camera.basis()?,
            focal,
            width,
            height,
        })
    }

    fn to_camera(&self, world: [f64; 3]) -> [f32; 3] {
        let offset: [f64; 3] = std::array::from_fn(|axis| world[axis] - self.eye[axis]);
        [self.basis.right, self.basis.up, self.basis.forward]
            .map(|axis| (0..3).map(|i| offset[i] * axis[i]).sum::<f64>() as f32)
    }

    fn to_screen(&self, [x, y, z]: [f32; 3]) -> [f64; 2] {
        let snap = |value: f32| (f64::from(value) * 256.0).round() / 256.0;
        [
            snap(self.width as f32 * 0.5 + x * self.focal / z),
            snap(self.height as f32 * 0.5 - y * self.focal / z),
        ]
    }

    fn triangle(&self, mut corners: [Corner; 3], layer: f32) -> Option<Triangle> {
        let mut points = corners.map(|corner| self.to_screen(corner.at));
        let mut area = edge(points[0], points[1], points[2]);
        if area < 0.0 {
            points.swap(1, 2);
            corners.swap(1, 2);
            area = -area;
        }
        let span = |axis: usize, limit: usize| {
            let values = points.map(|point| point[axis]);
            let low = values.into_iter().fold(f64::INFINITY, f64::min);
            let high = values.into_iter().fold(f64::NEG_INFINITY, f64::max);
            [
                low.floor().clamp(0.0, limit as f64) as usize,
                high.ceil().clamp(0.0, limit as f64) as usize,
            ]
        };
        let (columns, rows) = (span(0, self.width), span(1, self.height));
        (area > 0.0 && columns[0] < columns[1] && rows[0] < rows[1]).then(|| Triangle {
            points,
            depth: corners.map(|corner| 1.0 / corner.at[2]),
            values: corners.map(|corner| corner.values.map(|value| value / corner.at[2])),
            area,
            columns,
            rows,
            distance: corners.iter().map(|corner| corner.at[2]).sum(),
            layer,
        })
    }

    fn clip(&self, corners: [Corner; 3], layer: f32, out: &mut Vec<Triangle>) {
        let mut shape = [Corner::default(); 4];
        let mut count = 0;
        for index in 0..3 {
            let (current, next) = (&corners[index], &corners[(index + 1) % 3]);
            let (near, far) = (current.at[2] >= NEAR, next.at[2] >= NEAR);
            if near {
                shape[count] = *current;
                count += 1;
            }
            if near != far {
                let t = (NEAR - current.at[2]) / (next.at[2] - current.at[2]);
                shape[count] = current.toward(next, t);
                shape[count].at[2] = NEAR;
                count += 1;
            }
        }
        for index in 2..count {
            out.extend(self.triangle([shape[0], shape[index - 1], shape[index]], layer));
        }
    }
}

struct Scene<'a> {
    view: View,
    options: &'a RenderOptions,
    atlas: Option<AtlasSampler<'a>>,
}

struct Band<'a> {
    top: usize,
    rgba: &'a mut [u8],
    depth: &'a mut [f32],
}

impl Scene<'_> {
    fn corner(&self, origin: [f64; 3], vertex: &Vertex) -> Corner {
        let time = if self.options.animate {
            self.options.time
        } else {
            0.0
        };
        let local = animated_position(vertex, time);
        let shade = f32::from(vertex.shade[0]) * f32::from(vertex.shade[1]) / (255.0 * 255.0);
        let light = self.options.light.color(vertex.light, vertex.glow);
        let tint = |index: usize| f32::from(vertex.color[index]) / 255.0;
        let lit = |index: usize| tint(index) * shade * light[index];
        Corner {
            at: self.view.to_camera(std::array::from_fn(|axis| {
                origin[axis] + f64::from(local[axis])
            })),
            values: [lit(0), lit(1), lit(2), tint(3), vertex.uv[0], vertex.uv[1]],
        }
    }

    fn triangles(&self, origin: [f64; 3], mesh: &GpuMesh, out: &mut Vec<Triangle>) {
        let corners: Vec<Corner> = mesh
            .vertices
            .iter()
            .map(|vertex| self.corner(origin, vertex))
            .collect();
        for indices in mesh.indices.as_chunks::<3>().0 {
            let [Some(a), Some(b), Some(c)] = indices.map(|index| corners.get(index as usize))
            else {
                continue;
            };
            let layer = mesh.vertices[indices[0] as usize].anim;
            self.view.clip([*a, *b, *c], layer, out);
        }
    }

    fn shade(
        &self,
        [r, g, b, alpha, u, v]: [f32; 6],
        layer: f32,
        [x, y]: [usize; 2],
        opaque: bool,
    ) -> Option<[f32; 4]> {
        if layer > 49.5 {
            let screen = [
                (x as f32 + 0.5) / self.view.width as f32,
                1.0 - (y as f32 + 0.5) / self.view.height as f32,
            ];
            let atlas = self.atlas.as_ref()?;
            let layers = if layer > 50.5 { 16 } else { 15 };
            return Some(atlas.portal(screen, layers, self.options.time));
        }
        let texel = match &self.atlas {
            Some(atlas) => atlas.texel(u, v)?,
            None => [1.0; 4],
        };
        let alpha = match opaque {
            true if texel[3] < 0.5 => return None,
            true => 1.0,
            false => alpha * texel[3],
        };
        (alpha > 0.0).then_some([r * texel[0], g * texel[1], b * texel[2], alpha])
    }

    fn fill(&self, band: &mut Band<'_>, triangle: &Triangle, opaque: bool) {
        let width = self.view.width;
        let [a, b, c] = triangle.points;
        let sides = [(b, c), (c, a), (a, b)];
        let steps = sides.map(|(from, to)| to[1] - from[1]);
        let owned = sides.map(|(from, to)| to[1] > from[1] || to[1] == from[1] && to[0] < from[0]);
        let top = triangle.rows[0].max(band.top);
        let bottom = triangle.rows[1].min(band.top + band.depth.len() / width);
        for y in top..bottom {
            let start = [triangle.columns[0] as f64 + 0.5, y as f64 + 0.5];
            let mut edges = sides.map(|(from, to)| edge(from, to, start));
            for x in triangle.columns[0]..triangle.columns[1] {
                let weights = edges;
                for (value, step) in edges.iter_mut().zip(steps) {
                    *value += step;
                }
                if (0..3).any(|side| weights[side] < 0.0 || weights[side] == 0.0 && !owned[side]) {
                    continue;
                }
                let weights = weights.map(|weight| (weight / triangle.area) as f32);
                let blend = |values: [f32; 3]| {
                    weights[0] * values[0] + weights[1] * values[1] + weights[2] * values[2]
                };
                let depth = 1.0 / blend(triangle.depth);
                let index = (y - band.top) * width + x;
                if depth >= band.depth[index] {
                    continue;
                }
                let values = std::array::from_fn(|value| {
                    blend(triangle.values.map(|corner| corner[value])) * depth
                });
                let Some(color) = self.shade(values, triangle.layer, [x, y], opaque) else {
                    continue;
                };
                if opaque {
                    band.depth[index] = depth;
                }
                blend_over(
                    &mut band.rgba[index * 4..index * 4 + 4],
                    self.fog(color, depth),
                );
            }
        }
    }

    fn fog(&self, [r, g, b, alpha]: [f32; 4], depth: f32) -> [f32; 4] {
        let Some(fog) = self.options.fog.filter(|fog| fog.end > fog.start) else {
            return [r, g, b, alpha];
        };
        let amount = ((depth - fog.start) / (fog.end - fog.start)).clamp(0.0, 1.0);
        let mix = |value: f32, index: usize| {
            value.min(1.0) * (1.0 - amount) + f32::from(fog.color[index]) / 255.0 * amount
        };
        [mix(r, 0), mix(g, 1), mix(b, 2), alpha]
    }
}

fn blend_over(under: &mut [u8], color: [f32; 4]) {
    let alpha = color[3].clamp(0.0, 1.0);
    let below = f32::from(under[3]) / 255.0 * (1.0 - alpha);
    let total = (alpha + below).max(1e-6);
    for channel in 0..3 {
        let top = color[channel].clamp(0.0, 1.0) * 255.0;
        let mixed = (top * alpha + f32::from(under[channel]) * below) / total;
        under[channel] = mixed.round() as u8;
    }
    under[3] = (total * 255.0).round().min(255.0) as u8;
}

struct Canvas {
    rgba: Vec<u8>,
    depth: Vec<f32>,
    opaque: usize,
    translucent: usize,
}

fn draw(
    meshes: &[GpuChunkMesh],
    camera: &Camera,
    [width, height]: [usize; 2],
    options: &RenderOptions,
    atlas: Option<AtlasSampler<'_>>,
    clear: [u8; 4],
) -> Canvas {
    let mut canvas = Canvas {
        rgba: clear.repeat(width.saturating_mul(height)),
        depth: vec![f32::INFINITY; width.saturating_mul(height)],
        opaque: 0,
        translucent: 0,
    };
    let Some(view) = View::new(camera, width, height).filter(|_| !canvas.depth.is_empty()) else {
        return canvas;
    };
    let scene = Scene {
        view,
        options,
        atlas,
    };
    let (mut opaque, mut translucent) = (Vec::new(), Vec::new());
    for mesh in meshes {
        scene.triangles(mesh.origin, &mesh.opaque, &mut opaque);
        scene.triangles(mesh.origin, &mesh.translucent, &mut translucent);
    }
    translucent.sort_by(|left, right| right.distance.total_cmp(&left.distance));
    let rows = if width * height < 100_000 {
        height
    } else {
        BAND_ROWS
    };
    canvas
        .rgba
        .par_chunks_mut(rows * width * 4)
        .zip(canvas.depth.par_chunks_mut(rows * width))
        .enumerate()
        .for_each(|(band, (rgba, depth))| {
            let mut band = Band {
                top: band * rows,
                rgba,
                depth,
            };
            for triangle in &opaque {
                scene.fill(&mut band, triangle, true);
            }
            for triangle in &translucent {
                scene.fill(&mut band, triangle, false);
            }
        });
    canvas.opaque = opaque.len();
    canvas.translucent = translucent.len();
    canvas
}

pub fn render_gpu_meshes(
    meshes: &[GpuChunkMesh],
    camera: &Camera,
    width: usize,
    height: usize,
    options: &RenderOptions,
    atlas: Option<&AtlasImage>,
) -> RenderResult {
    let [r, g, b] = options.background;
    let sampler = atlas.and_then(|image| AtlasSampler::new(image, None, options));
    let clear = [r, g, b, 255];
    let canvas = draw(meshes, camera, [width, height], options, sampler, clear);
    RenderResult {
        width,
        height,
        rgb: canvas
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b])
            .collect(),
        opaque_triangles: canvas.opaque,
        translucent_triangles: canvas.translucent,
    }
}

pub fn render_gpu_meshes_rgba(
    meshes: &[GpuChunkMesh],
    camera: &Camera,
    width: usize,
    height: usize,
    options: &RenderOptions,
    atlas: Option<&AtlasImage>,
    atlas_pixels: Option<&[u8]>,
) -> RgbaRenderResult {
    let sampler = atlas.and_then(|image| AtlasSampler::new(image, atlas_pixels, options));
    let canvas = draw(meshes, camera, [width, height], options, sampler, [0; 4]);
    RgbaRenderResult {
        width,
        height,
        rgba: canvas.rgba,
        opaque_triangles: canvas.opaque,
        translucent_triangles: canvas.translucent,
    }
}

fn save_png(path: &Path, size: [u32; 2], color: png::ColorType, data: &[u8]) -> Result<()> {
    let expected = size[0] as usize * size[1] as usize * color.samples();
    if data.len() != expected {
        bail!("pixel buffer has {} bytes, expected {expected}", data.len());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), size[0], size[1]);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(data)?;
    Ok(())
}

pub fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<()> {
    save_png(path, [width, height], png::ColorType::Rgb, rgb)
}

pub fn write_png_rgba(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    save_png(path, [width, height], png::ColorType::Rgba, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voxel::{GpuMeshOptions, mesh_gpu_chunk};
    use mcseedr_core::{AtlasAnimation, VoxelBlock, VoxelFluid, VoxelSource};
    use std::io::Read;

    struct Cube;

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

        fn voxel(&self, x: i32, y: i32, z: i32) -> Option<VoxelBlock> {
            ([x, y, z] == [8, 4, 8])
                .then(|| VoxelBlock::untextured([140, 100, 70], true, true, VoxelFluid::None))
        }
    }

    fn cube_mesh() -> GpuChunkMesh {
        let mut sources: [Option<&dyn VoxelSource>; 9] = [None; 9];
        sources[4] = Some(&Cube);
        mesh_gpu_chunk(&sources, &GpuMeshOptions::default())
    }

    fn solid_atlas(color: [u8; 4]) -> AtlasImage {
        AtlasImage {
            width: 2,
            height: 2,
            mip_levels: vec![color.repeat(4)],
            tile_size: 1,
            cell_size: 1,
            tile_cols: 2,
            ..AtlasImage::default()
        }
    }

    fn mesh(vertices: Vec<Vertex>, translucent: bool) -> GpuChunkMesh {
        let part = GpuMesh {
            indices: (0..vertices.len() as u32).collect(),
            vertices,
        };
        let mut chunk = GpuChunkMesh::default();
        if translucent {
            chunk.translucent = part;
        } else {
            chunk.opaque = part;
        }
        chunk
    }

    fn center(image: &RenderResult) -> [u8; 3] {
        let offset = (image.height / 2 * image.width + image.width / 2) * 3;
        [0, 1, 2].map(|channel| image.rgb[offset + channel])
    }

    #[test]
    fn renders_a_real_cube_mesh() {
        let camera = Camera::look_at([13.0, 8.0, 13.0], [8.5, 4.5, 8.5], 55.0);
        let options = RenderOptions::default();
        let image = render_gpu_meshes(&[cube_mesh()], &camera, 160, 120, &options, None);
        assert_eq!(image.rgb.len(), 160 * 120 * 3);
        assert_eq!(image.opaque_triangles, 12);
        let changed = image
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|pixel| **pixel != options.background)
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
        let camera = Camera::look_at([13.0, 8.0, 13.0], [30.0, 8.0, 30.0], 55.0);
        let options = RenderOptions::default();
        let image = render_gpu_meshes(&[cube_mesh()], &camera, 64, 64, &options, None);
        assert_eq!(image.opaque_triangles, 0);
        assert_eq!(image.rgb, options.background.repeat(64 * 64));
    }

    #[test]
    fn texture_light_and_shade_multiply_like_the_jar_shader() {
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, 1.0],
            light: 0.0,
            glow: 1.0,
            shade: [128, 255, 0, 0],
            ..Vertex::default()
        };
        let chunk = mesh(
            vec![vertex(-4.0, -4.0), vertex(4.0, -4.0), vertex(0.0, 6.0)],
            false,
        );
        let camera = Camera::look_at([0.0, 0.0, 3.0], [0.0, 0.0, 1.0], 55.0);
        let options = RenderOptions::default();
        let atlas = solid_atlas([255, 128, 0, 255]);
        let image = render_gpu_meshes(&[chunk], &camera, 64, 64, &options, Some(&atlas));
        assert_eq!(center(&image), [128, 64, 0]);
    }

    #[test]
    fn raster_selects_animated_frames_and_portal_layers() {
        let vertex = |x: f32, y: f32, anim: f32, uv: [f32; 2]| Vertex {
            position: [x, y, 1.0],
            uv,
            anim,
            ..Vertex::default()
        };
        let detail = DetailTexture {
            width: 1,
            height: 1,
            rgba: vec![200, 100, 50, 255],
        };
        let mut pixels = [255u8; 4].repeat(32 * 32);
        for row in pixels.chunks_exact_mut(32 * 4).take(16) {
            row[16 * 4..].copy_from_slice(&[255, 0, 0, 255].repeat(16));
        }
        let atlas = AtlasImage {
            width: 32,
            height: 32,
            mip_levels: vec![pixels],
            tile_size: 16,
            cell_size: 16,
            tile_cols: 2,
            animations: vec![AtlasAnimation {
                tile: 1,
                size: [16, 16],
                frames: vec![
                    [0u8, 255, 0, 255].repeat(16 * 16),
                    [0u8, 0, 255, 255].repeat(16 * 16),
                ],
                frame_ms: vec![1000, 1000],
                interpolate: false,
                total_ms: 2000,
            }],
            end_sky: Some(detail.clone()),
            end_portal: Some(detail),
            ..AtlasImage::default()
        };
        let camera = Camera::look_at([0.5, 0.5, 3.0], [0.5, 0.5, 1.0], 55.0);
        let show = |anim: f32, translucent: bool, uv: [[f32; 2]; 3], time: f32, animate: bool| {
            let [a, b, c] = uv;
            let chunk = mesh(
                vec![
                    vertex(-4.0, -4.0, anim, a),
                    vertex(5.0, -4.0, anim, b),
                    vertex(0.5, 8.0, anim, c),
                ],
                translucent,
            );
            let options = RenderOptions {
                time,
                animate,
                ..RenderOptions::default()
            };
            center(&render_gpu_meshes(
                &[chunk],
                &camera,
                64,
                64,
                &options,
                Some(&atlas),
            ))
        };
        let tile = [[0.75, 0.25]; 3];
        assert_eq!(show(0.0, false, tile, 0.0, false), [255, 0, 0]);
        assert_eq!(show(0.0, false, tile, 0.0, true), [0, 255, 0]);
        assert_eq!(show(0.0, false, tile, 1.1, true), [0, 0, 255]);
        let local = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
        let [portal, gateway] = [50.0, 51.0].map(|anim| show(anim, true, local, 0.0, true));
        assert!(
            portal[2] > 60 && gateway[2] > portal[2],
            "{portal:?} {gateway:?}"
        );
    }

    #[test]
    fn translucent_triangles_blend_far_to_near_without_writing_depth() {
        let vertex = |position: [f32; 3], color: [u8; 4]| Vertex {
            position,
            color,
            ..Vertex::default()
        };
        let red = [255, 0, 0, 128];
        let blue = [0, 0, 255, 128];
        let near_first = mesh(
            vec![
                vertex([-2.0, -2.0, -2.0], blue),
                vertex([2.0, -2.0, -2.0], blue),
                vertex([0.0, 2.0, -2.0], blue),
                vertex([-6.0, -6.0, -6.0], red),
                vertex([6.0, -6.0, -6.0], red),
                vertex([0.0, 6.0, -6.0], red),
            ],
            true,
        );
        let camera = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 55.0);
        let options = RenderOptions::default();
        let image = render_gpu_meshes_rgba(&[near_first], &camera, 64, 64, &options, None, None);
        let offset = (32 * 64 + 32) * 4;
        let [r, _, b, a] = [0, 1, 2, 3].map(|channel| image.rgba[offset + channel]);
        assert!((80..90).contains(&r) && (165..175).contains(&b), "{r} {b}");
        assert!((185..195).contains(&a), "{a}");
    }

    #[test]
    fn shared_edges_blend_once() {
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, -2.0],
            color: [255, 255, 255, 128],
            ..Vertex::default()
        };
        let [a, b, c, d] = [
            vertex(-3.0, -3.0),
            vertex(3.0, -3.0),
            vertex(3.0, 3.0),
            vertex(-3.0, 3.0),
        ];
        let camera = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 55.0);
        let options = RenderOptions {
            background: [0; 3],
            ..RenderOptions::default()
        };
        let chunk = mesh(vec![a, b, c, a, c, d], true);
        let image = render_gpu_meshes(&[chunk], &camera, 64, 64, &options, None);
        assert_eq!(image.rgb, [128, 128, 128].repeat(64 * 64));
    }

    #[test]
    fn clips_triangles_across_the_near_plane() {
        let vertex = |position: [f32; 3]| Vertex {
            position,
            color: [255, 0, 0, 255],
            ..Vertex::default()
        };
        let chunk = mesh(
            vec![
                vertex([-10.0, -10.0, 0.5]),
                vertex([10.0, -10.0, -1.0]),
                vertex([0.0, 10.0, -1.0]),
            ],
            false,
        );
        let camera = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 55.0);
        let options = RenderOptions::default();
        let image = render_gpu_meshes(&[chunk], &camera, 64, 64, &options, None);
        assert!(image.opaque_triangles > 0);
        assert_eq!(center(&image), [255, 0, 0]);
    }

    #[test]
    fn fog_reaches_its_colour_at_the_end_distance() {
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, -10.0],
            ..Vertex::default()
        };
        let chunk = mesh(
            vec![vertex(-20.0, -20.0), vertex(20.0, -20.0), vertex(0.0, 30.0)],
            false,
        );
        let camera = Camera::look_at([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 55.0);
        let at = |end: f32| {
            let options = RenderOptions {
                fog: Some(Fog {
                    color: [5, 5, 51],
                    start: 0.0,
                    end,
                }),
                ..RenderOptions::default()
            };
            center(&render_gpu_meshes(
                std::slice::from_ref(&chunk),
                &camera,
                64,
                64,
                &options,
                None,
            ))
        };
        assert_eq!(at(10.0), [5, 5, 51]);
        assert_eq!(at(20.0), [130, 130, 153]);
    }

    #[test]
    fn rejects_a_wrong_pixel_buffer() {
        let path = std::env::temp_dir().join("mcseedr-wrong-buffer.png");
        assert!(write_png(&path, 4, 4, &[0u8; 10]).is_err());
    }
}
