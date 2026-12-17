use crate::camera::Camera;
use crate::mesh::ChunkMesh;
use anyhow::{Context, Result, bail};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub background: [u8; 3],
    pub fog_start: f64,
    pub fog_end: f64,
    pub near: f64,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            background: [135, 180, 235],
            fog_start: 140.0,
            fog_end: 460.0,
            near: 0.05,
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
    let t = ((depth as f64 - options.fog_start) / (options.fog_end - options.fog_start))
        .clamp(0.0, 1.0) as f32;
    [
        mix(color[0], background[0], t),
        mix(color[1], background[1], t),
        mix(color[2], background[2], t),
    ]
}

struct Target<'a> {
    width: usize,
    height: usize,
    rgb: &'a mut [u8],
    depth: &'a mut [f32],
    options: &'a RenderOptions,
}

impl Target<'_> {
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
        let base = fog_color(
            [a.color[0], a.color[1], a.color[2]],
            (a.z + b.z + c.z) / 3.0,
            self.options,
            self.options.background,
        );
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
                if z < self.depth[index] {
                    self.depth[index] = z;
                    let color = fog_color(base, z, self.options, self.options.background);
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
        let base = fog_color(
            [a.color[0], a.color[1], a.color[2]],
            (a.z + b.z + c.z) / 3.0,
            self.options,
            self.options.background,
        );
        let alpha = a.color[3] as f32 / 255.0;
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
                if z < self.depth[index] {
                    let color = fog_color(base, z, self.options, self.options.background);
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
                VoxelBlock {
                    color: [140, 100, 70],
                    air: false,
                    opaque: true,
                    full_cube: true,
                    fluid: VoxelFluid::None,
                },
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
    fn rejects_a_wrong_pixel_buffer() {
        let path = std::env::temp_dir().join("mcseedr-wrong-buffer.png");
        assert!(write_png(&path, 4, 4, &[0u8; 10]).is_err());
    }
}
