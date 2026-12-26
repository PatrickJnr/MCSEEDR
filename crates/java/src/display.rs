use super::*;

const PLAINS: (f32, f32) = (0.8, 0.4);

impl ChunkData {
    pub fn display(
        version: McVersion,
        textures: Option<&BlockTextures>,
        dimension: Dimension,
        height: i32,
        block: impl Fn(i32, i32, i32) -> &'static str,
    ) -> Result<Self> {
        let registry = BlockRegistry::for_version(version);
        let shapes = SpawnTables::for_blocks(&registry);
        let mut models = vec![Arc::new(BlockModel::default())];
        let mut names: Vec<&'static str> = Vec::new();
        let mut block_palette = Vec::new();
        let mut blocks = Vec::with_capacity(height.max(0) as usize * 256);
        let mut surface_heights = vec![0; 256];
        for index in 0..height * 256 {
            let (x, y, z) = (index % 16, index / 256, index / 16 % 16);
            let name = block(x, y, z);
            let known = names.iter().position(|known| *known == name);
            let entry = match known {
                Some(entry) => entry,
                None => {
                    let state = match name {
                        "short_grass" => registry
                            .parse_state_str(name)
                            .or_else(|_| registry.parse_state_str("grass")),
                        _ => registry.parse_state_str(name),
                    }?;
                    let entry = describe_block(&registry, &shapes, state, textures, &mut models);
                    block_palette.push(entry);
                    names.push(name);
                    names.len() - 1
                }
            };
            if !block_palette[entry].air {
                surface_heights[(z * 16 + x) as usize] = y;
            }
            blocks.push(entry as u16);
        }
        let (warm, wet) = PLAINS;
        let tint = |color: Option<[u8; 3]>, other: [u8; 3]| color.unwrap_or(other);
        Ok(Self {
            position: ChunkPos::new(0, 0),
            dimension,
            min_y: 0,
            height,
            blocks,
            block_palette,
            biome_quarts: vec![0; (height >> 2).max(1) as usize * 16],
            biome_palette: vec![BiomeEntry {
                registry_id: 0,
                name: "minecraft:plains".to_string(),
                grass_tint: tint(textures.map(|t| t.grass_color(warm, wet)), [145, 189, 89]),
                foliage_tint: tint(textures.map(|t| t.foliage_color(warm, wet)), [119, 171, 47]),
                dry_foliage_tint: tint(
                    textures.map(|t| t.dry_foliage_color(warm, wet)),
                    [92, 105, 66],
                ),
                water_tint: [63, 118, 228],
                swamp_grass: false,
            }],
            surface_heights,
            models,
            block_entities: Vec::new(),
            mobs: Vec::new(),
            streams: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_chunk_is_built_from_block_names() {
        let show = |height, block: fn(i32, i32, i32) -> &'static str| {
            ChunkData::display(McVersion::LATEST, None, Dimension::Overworld, height, block)
        };
        let chunk = show(8, |x, y, z| match y {
            0..=2 => "stone",
            3 if (x, z) == (4, 9) => "water",
            3 => "grass_block",
            4 if (x, z) == (2, 2) => "oak_log[axis=x]",
            _ => "air",
        })
        .expect("every block name is known");
        assert_eq!(chunk.block_palette.len(), 5);
        assert_eq!(chunk.surface_y(2, 2), Some(4));
        assert_eq!(chunk.surface_y(0, 0), Some(3));
        let at = |x, y, z| chunk.voxel(x, y, z).expect("inside the chunk");
        assert_eq!(at(4, 3, 9).fluid, VoxelFluid::Water);
        assert_eq!(at(5, 3, 9).tint, [145, 189, 89]);
        assert!(at(0, 7, 0).air);
        assert!(show(1, |_, _, _| "no_such_block").is_err());
    }
}
