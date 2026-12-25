use crate::actors::MobSpot;
use crate::camera::Camera;
use crate::raster::{RenderOptions, RgbaRenderResult, render_gpu_meshes_rgba};
use crate::voxel::GpuChunkMesh;
use mcseedr_core::{ActorClip, AtlasImage};
use rayon::prelude::*;

const TOWARD: [f64; 3] = [-0.548, 0.2, 0.812];
const FOV: f64 = 16.0;
const FILL: f64 = 0.94;
const MAP_FOV: f64 = 1.0;
const FINER: usize = 2;

fn portrait(mesh: &GpuChunkMesh) -> Option<Camera> {
    let basis = Camera::look_at(TOWARD, [0.0; 3], FOV).basis()?;
    let axes = [basis.right, basis.up, basis.forward];
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    let corners = [&mesh.opaque, &mesh.translucent].map(|part| &part.vertices);
    for corner in corners.into_iter().flatten() {
        for (axis, along) in axes.iter().enumerate() {
            let at: f64 = (0..3)
                .map(|i| along[i] * f64::from(corner.position[i]))
                .sum();
            low[axis] = low[axis].min(at);
            high[axis] = high[axis].max(at);
        }
    }
    let half = ((high[0] - low[0]).max(high[1] - low[1]) * 0.5).max(1e-3);
    let away = half / FILL / (FOV * 0.5).to_radians().tan() + (high[2] - low[2]) * 0.5;
    let middle: [f64; 3] = std::array::from_fn(|axis| (low[axis] + high[axis]) * 0.5);
    let at = |back: f64| -> [f64; 3] {
        std::array::from_fn(|i| {
            axes[0][i] * middle[0] + axes[1][i] * middle[1] + axes[2][i] * (middle[2] - back)
        })
    };
    (low[0] <= high[0]).then(|| Camera::look_at(at(away), at(0.0), FOV))
}

fn shrink(image: &[u8], cell: usize) -> Vec<u8> {
    let wide = cell * FINER;
    let pixels = image.as_chunks::<4>().0;
    let small = (0..cell * cell).flat_map(|index| {
        let (x, y) = (index % cell * FINER, index / cell * FINER);
        let mut total = [0u32; 4];
        for step in 0..FINER * FINER {
            let [r, g, b, a] = pixels[(y + step / FINER) * wide + x + step % FINER].map(u32::from);
            for (sum, value) in total.iter_mut().zip([r * a, g * a, b * a, a]) {
                *sum += value;
            }
        }
        let [r, g, b, a] = total;
        let color = [r, g, b].map(|value| (value / a.max(1)) as u8);
        [
            color[0],
            color[1],
            color[2],
            (a / (FINER * FINER) as u32) as u8,
        ]
    });
    small.collect()
}

fn standing(atlas: &AtlasImage, clip: &ActorClip, yaw: f32) -> GpuChunkMesh {
    let mut mesh = GpuChunkMesh::default();
    let spot = MobSpot {
        look: "".into(),
        at: [0.0; 3],
        yaw,
        light: [1.0, 0.0],
    };
    let size = [atlas.width, atlas.height].map(|side| side as f32);
    mesh.draw_mob(clip, 0.0, &spot, size);
    mesh
}

fn picture(atlas: &AtlasImage, mesh: GpuChunkMesh, camera: &Camera, cell: usize) -> Vec<u8> {
    let side = cell * FINER;
    let options = RenderOptions::default();
    let image = render_gpu_meshes_rgba(&[mesh], camera, side, side, &options, Some(atlas), None);
    shrink(&image.rgba, cell)
}

pub fn render_mob(atlas: &AtlasImage, clip: &ActorClip, cell: usize) -> Option<Vec<u8>> {
    let mesh = standing(atlas, clip, 0.0);
    let camera = portrait(&mesh)?;
    Some(picture(atlas, mesh, &camera, cell))
}

pub fn render_mob_from_above(
    atlas: &AtlasImage,
    clip: &ActorClip,
    yaw: f32,
    scale: usize,
) -> (usize, Vec<u8>) {
    let [wide, deep] = [0, 2].map(|axis| clip.high[axis].max(-clip.low[axis]).max(0.0));
    let cell = (wide.hypot(deep) * scale as f32).ceil() as usize * 2 + 2;
    let away = cell as f64 * 0.5 / scale as f64 / (MAP_FOV * 0.5).to_radians().tan();
    let camera = Camera {
        up: [0.0, 0.0, -1.0],
        ..Camera::look_at([0.0, away, 0.0], [0.0; 3], MAP_FOV)
    };
    let mesh = standing(atlas, clip, yaw);
    (cell, picture(atlas, mesh, &camera, cell))
}

pub fn render_mob_sheet(
    atlas: &AtlasImage,
    clips: &[Option<ActorClip>],
    columns: usize,
    cell: usize,
) -> RgbaRenderResult {
    let rows = clips.len().div_ceil(columns).max(1);
    let (width, height) = (columns * cell, rows * cell);
    let mut rgba = vec![0u8; width * height * 4];
    let faces: Vec<Option<Vec<u8>>> = clips
        .par_iter()
        .map(|clip| render_mob(atlas, clip.as_ref()?, cell))
        .collect();
    for (index, face) in faces.iter().enumerate() {
        let (left, top) = (index % columns * cell, index / columns * cell);
        let lines = face.iter().flat_map(|face| face.chunks_exact(cell * 4));
        for (row, line) in lines.enumerate() {
            let start = ((top + row) * width + left) * 4;
            rgba[start..start + line.len()].copy_from_slice(line);
        }
    }
    RgbaRenderResult {
        width,
        height,
        rgba,
        opaque_triangles: 0,
        translucent_triangles: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{PlayerPose, player_clip};

    #[test]
    fn a_portrait_fills_its_cell_and_leaves_the_rest_clear() {
        let atlas = AtlasImage {
            width: 64,
            height: 96,
            mip_levels: vec![[200, 120, 40, 255].repeat(64 * 96)],
            ..AtlasImage::default()
        };
        let pose = PlayerPose {
            slim: false,
            idle: false,
            walk: false,
        };
        let clip = player_clip(false, false, pose, [0; 2]);
        let sheet = render_mob_sheet(&atlas, &[None, Some(clip)], 2, 64);
        assert_eq!((sheet.width, sheet.height), (128, 64));
        let solid = |x: usize, y: usize| sheet.rgba[(y * 128 + x) * 4 + 3] > 200;
        assert!((0..64).all(|x| (0..64).all(|y| !solid(x, y))));
        let rows: Vec<usize> = (0..64)
            .filter(|y| (64..128).any(|x| solid(x, *y)))
            .collect();
        assert!(rows[0] <= 6 && rows[rows.len() - 1] >= 57, "{rows:?}");
        assert!(solid(96, 32) && !solid(66, 32));
    }
}
