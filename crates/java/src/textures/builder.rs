use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sprite {
    pub(super) tile: u16,
    pub(super) size: [u32; 2],
}

struct FrameLayout {
    size: [usize; 2],
    sequence: Vec<(usize, u32)>,
    interpolate: bool,
}

#[derive(Clone, Default)]
pub(super) struct RawModel {
    pub(super) textures: HashMap<String, String>,
    pub(super) elements: Option<Vec<Value>>,
    pub(super) display: HashMap<String, Value>,
    pub(super) cross: bool,
    pub(super) tinted_cross: bool,
    pub(super) leaves: bool,
    pub(super) forced_translucent: HashSet<String>,
    pub(super) ambient_occlusion: Option<bool>,
}

pub(super) struct Builder {
    asset_root: Root,
    model_root: Option<Root>,
    overrides: Vec<Root>,
    levels: Vec<Vec<u8>>,
    used: Vec<bool>,
    next_tile: u32,
    sprites: HashMap<String, Sprite>,
    appearances: HashMap<String, BlockAppearance>,
    blockstates: HashMap<String, Value>,
    model_cache: HashMap<String, Option<RawModel>>,
    items: HashMap<String, Value>,
    texture_count: u32,
    source: String,
    animations: Vec<AtlasAnimation>,
    grass_colormap: Option<Vec<[u8; 3]>>,
    foliage_colormap: Option<Vec<[u8; 3]>>,
    dry_foliage_colormap: Option<Vec<[u8; 3]>>,
}

impl Builder {
    pub(super) fn new(store: AssetStore) -> Self {
        let AssetStore {
            mut roots,
            source,
            model_source,
        } = store;
        let asset_root = roots.pop().expect("asset store has a base root");
        Self {
            asset_root,
            model_root: model_source,
            overrides: roots,
            levels: (0..ATLAS_MIP_LEVELS)
                .map(|level| vec![0u8; ((ATLAS_SIZE >> level).pow(2) * 4) as usize])
                .collect(),
            used: vec![false; (ATLAS_TILE_COLS * SHEET_TOP / ATLAS_CELL) as usize],
            next_tile: 0,
            sprites: HashMap::new(),
            appearances: HashMap::new(),
            blockstates: HashMap::new(),
            model_cache: HashMap::new(),
            items: HashMap::new(),
            texture_count: 0,
            source,
            animations: Vec::new(),
            grass_colormap: None,
            foliage_colormap: None,
            dry_foliage_colormap: None,
        }
    }

    fn read_model(&self, rel: &str) -> Option<Vec<u8>> {
        if let Some(root) = &self.model_root
            && let Some(data) = root.read(rel)
        {
            return Some(data);
        }
        for root in &self.overrides {
            if let Some(data) = root.read(rel) {
                return Some(data);
            }
        }
        let candidates = [
            rel.to_string(),
            rel.strip_prefix("assets/minecraft/")
                .unwrap_or(rel)
                .to_string(),
        ];
        if let Some(data) = self.asset_root.read(&candidates[0]) {
            return Some(data);
        }
        self.asset_root.read(&candidates[1])
    }

    fn files(&self, folder: &str, ending: &str) -> Vec<String> {
        let roots = self.overrides.iter().chain([&self.asset_root]);
        let roots = roots.chain(&self.model_root);
        let prefixes = [format!("assets/minecraft/{folder}/"), format!("{folder}/")];
        let mut names: Vec<String> = roots
            .flat_map(|root| {
                prefixes.iter().flat_map(|prefix| {
                    let files = root.list(prefix).into_iter();
                    files.filter_map(|file| {
                        let name = file.strip_prefix(prefix.as_str())?.strip_suffix(ending)?;
                        Some(name.to_string())
                    })
                })
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn read_json(&self, rel: &str) -> Option<Value> {
        serde_json::from_slice(&self.read_model(&format!("assets/minecraft/{rel}.json"))?).ok()
    }

    pub(super) fn build(&mut self) -> Option<Arc<BlockTextures>> {
        self.grass_colormap = self.load_colormap("grass");
        self.foliage_colormap = self.load_colormap("foliage");
        self.dry_foliage_colormap = self.load_colormap("dry_foliage");
        let white = Image {
            width: TILE_SIZE as usize,
            height: TILE_SIZE as usize,
            rgba: vec![255; (TILE_SIZE * TILE_SIZE * 4) as usize],
        };
        self.place_sprite(&mip_chain(
            white,
            MipStrategy::Mean,
            0.0,
            ATLAS_MIP_LEVELS as usize,
        ))?;
        let states = self.files("blockstates", ".json");
        for block in &states {
            let Some(json) = self.read_json(&format!("blockstates/{block}")) else {
                continue;
            };
            for model_ref in all_model_refs(&json) {
                let _ = self.model(&model_ref);
            }
            self.blockstates.insert(block.clone(), json);
        }
        let mut model_keys: Vec<String> = self.model_cache.keys().cloned().collect();
        model_keys.sort();
        let loaded: Vec<RawModel> = model_keys
            .iter()
            .filter_map(|key| self.model_cache.get(key).and_then(|entry| entry.clone()))
            .collect();
        for raw in &loaded {
            self.preload_model_tiles(raw);
        }
        for block in &states {
            for name in block_entity_textures(block) {
                let _ = self.tile_for_texture(&name);
            }
            let appearance = self.resolve_block(block).unwrap_or_default();
            if appearance != BlockAppearance::default() {
                self.appearances.insert(block.clone(), appearance);
            }
        }
        self.load_items();
        for (name, tile) in [
            ("water", "water_still"),
            ("flowing_water", "water_still"),
            ("bubble_column", "water_still"),
            ("lava", "lava_still"),
            ("flowing_lava", "lava_still"),
        ] {
            if let Some(tile) = self.tile_for_texture(tile) {
                self.appearances.insert(
                    name.to_string(),
                    BlockAppearance {
                        face_tiles: [tile; 6],
                        plant_tile: 0,
                        cube: true,
                    },
                );
            }
        }
        if self.next_tile <= 1 {
            return None;
        }
        let read = |path: &str| {
            self.read_asset_rel(&[format!("assets/minecraft/{path}"), path.to_string()])
        };
        let fonts = letter_sets(&read);
        let sheets = self.load_sheets(&fonts);
        let letters = letters(
            &fonts,
            ATLAS_SIZE,
            |path| sheets.get(path).copied(),
            |x, y| self.levels[0][((y * ATLAS_SIZE + x) * 4 + 3) as usize] > 0,
        );
        let player_default_wide = [
            "player/wide/steve.png",
            "steve.png",
            "player/wide/alex.png",
            "alex.png",
            "char.png",
        ]
        .iter()
        .find_map(|path| self.read_entity_png(path));
        let player_default_slim = [
            "player/slim/alex.png",
            "player/slim/steve.png",
            "alex.png",
            "player/wide/steve.png",
            "steve.png",
            "char.png",
        ]
        .iter()
        .find_map(|path| self.read_entity_png(path));
        let detail = |names: &[&str]| self.jar_image(names).map(DetailTexture::from);
        let end_sky = detail(&["environment/end_sky", "misc/tunnel"]);
        let end_portal = detail(&[
            "entity/end_portal/end_portal",
            "entity/end_portal",
            "misc/particlefield",
        ]);
        let clouds = detail(&["environment/clouds"]);
        let environment = Some(self.environment_sheet());
        let white_u = (ATLAS_PAD as f32 + TILE_SIZE as f32 * 0.5) / ATLAS_SIZE as f32;
        let white_v = white_u;
        let flow_tiles = ["water_flow", "lava_flow", "water_overlay"]
            .map(|name| self.tile_for_texture(name).unwrap_or(0));
        let speck_tiles = SPECK_FILES
            .iter()
            .map(|name| self.speck_tiles(name))
            .collect();
        self.fill_sheet_levels();
        let atlas = AtlasImage {
            id: NEXT_ATLAS_ID.fetch_add(1, Ordering::Relaxed),
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            mip_levels: std::mem::take(&mut self.levels),
            tile_size: TILE_SIZE,
            cell_size: ATLAS_CELL,
            tile_cols: ATLAS_TILE_COLS,
            pad: ATLAS_PAD,
            tile_count: self.used.iter().filter(|used| **used).count() as u32,
            white_uv: [white_u, white_v],
            source: self.source.clone(),
            texture_count: self.texture_count,
            animations: std::mem::take(&mut self.animations),
            flow_tiles,
            speck_tiles,
            end_sky,
            end_portal,
            clouds,
            environment,
        };
        let textures = Arc::new(BlockTextures {
            atlas,
            appearances: std::mem::take(&mut self.appearances),
            states: std::mem::take(&mut self.blockstates),
            defs: self.model_cache.clone(),
            items: std::mem::take(&mut self.items),
            sheets,
            letters,
            sprites: std::mem::take(&mut self.sprites),
            state_cache: Mutex::new(HashMap::new()),
            source: self.source.clone(),
            texture_count: self.texture_count,
            player_default_wide,
            player_default_slim,
            grass_colormap: self.grass_colormap.take(),
            foliage_colormap: self.foliage_colormap.take(),
            dry_foliage_colormap: self.dry_foliage_colormap.take(),
            mobs: Mobs::default(),
        });
        Some(textures)
    }

    fn speck_tiles(&mut self, name: &str) -> Vec<u16> {
        let json = self.read_json(&format!("particles/{name}"));
        let names = json.as_ref().and_then(|json| json["textures"].as_array());
        let names = names.into_iter().flatten().filter_map(Value::as_str);
        names
            .filter_map(|name| {
                let name = name.strip_prefix("minecraft:").unwrap_or(name);
                self.tile_for_texture(&format!("particle/{name}"))
            })
            .collect()
    }

    fn load_items(&mut self) {
        let mut names = self.files("items", ".json");
        let plain = names.is_empty();
        if plain {
            names = self.files("models/item", ".json");
        }
        for item in names {
            let tree = if plain {
                let drawn = matches!(&*item, "bow" | "crossbow");
                let file = drawn.then(|| self.read_json(&format!("models/item/{item}")));
                Some(plain_item_tree(&item, file.flatten()))
            } else {
                let json = self.read_json(&format!("items/{item}"));
                json.and_then(|mut json| json.get_mut("model").map(Value::take))
            };
            let Some(tree) = tree else {
                continue;
            };
            for name in item_model_names(&tree) {
                if let Some(raw) = self.model(&name) {
                    self.preload_model_tiles(&raw);
                }
            }
            self.items.insert(item, tree);
        }
    }

    fn preload_model_tiles(&mut self, raw: &RawModel) {
        let mut names: Vec<String> = raw
            .textures
            .values()
            .map(|value| normalize_texture(&resolve_texture(raw, value)))
            .collect();
        if let Some(elements) = raw.elements.as_ref() {
            for element in elements {
                let Some(faces) = element.get("faces").and_then(Value::as_object) else {
                    continue;
                };
                for face in faces.values() {
                    if let Some(texture) = face.get("texture").and_then(Value::as_str) {
                        names.push(normalize_texture(
                            &resolve_ref(raw, texture).unwrap_or_default(),
                        ));
                    }
                }
            }
        }
        names.sort();
        names.dedup();
        for name in names {
            if !name.is_empty() {
                let _ = self.tile_for_texture(&name);
            }
        }
    }

    fn resolve_block(&mut self, block: &str) -> Option<BlockAppearance> {
        let model_ref = self.blockstates.get(block).and_then(usual_model)?;
        let model = self.model(&model_ref)?;
        if model.cross && !self.has_cube_element(&model) {
            let texture = model.textures.get("cross").cloned().or_else(|| {
                model
                    .textures
                    .iter()
                    .min_by(|left, right| left.0.cmp(right.0))
                    .map(|(_, value)| value.clone())
            })?;
            return Some(BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: self.tile_for_texture(&normalize_texture(&texture))?,
                cube: false,
            });
        }
        if !self.has_cube_element(&model) {
            return None;
        }
        let order = ["east", "west", "up", "down", "south", "north"];
        let mut face_tiles = [0u16; 6];
        for element in model.elements.iter().flatten() {
            let Some(faces) = element.get("faces").and_then(Value::as_object) else {
                continue;
            };
            for (index, dir) in order.iter().enumerate() {
                if face_tiles[index] != 0 {
                    continue;
                }
                let texture = faces
                    .get(*dir)
                    .and_then(|face| face.get("texture")?.as_str());
                let resolved = texture.and_then(|texture| resolve_ref(&model, texture));
                let tile =
                    resolved.and_then(|name| self.tile_for_texture(&normalize_texture(&name)));
                face_tiles[index] = tile.unwrap_or(0);
            }
        }
        let cube = face_tiles.iter().all(|tile| *tile != 0);
        cube.then_some(BlockAppearance {
            face_tiles,
            plant_tile: 0,
            cube,
        })
    }

    fn has_cube_element(&self, model: &RawModel) -> bool {
        self.full_cube_element(model).is_some()
    }

    fn full_cube_element<'a>(&self, model: &'a RawModel) -> Option<&'a Value> {
        let elements = model.elements.as_ref()?;
        elements.iter().find(|element| {
            let from = element.get("from").and_then(Value::as_array);
            let to = element.get("to").and_then(Value::as_array);
            let full = |value: Option<&Vec<Value>>, target: f64| {
                value.is_some_and(|array| {
                    array.len() == 3
                        && array
                            .iter()
                            .all(|v| v.as_f64().is_some_and(|n| (n - target).abs() < 0.01))
                })
            };
            full(from, 0.0) && full(to, 16.0)
        })
    }

    fn model(&mut self, model_ref: &str) -> Option<RawModel> {
        let normalized = normalize_model_ref(model_ref);
        if let Some(cached) = self.model_cache.get(&normalized) {
            return cached.clone();
        }
        let result = self.load_model(&normalized, 0);
        self.model_cache.insert(normalized, result.clone());
        result
    }

    fn load_model(&mut self, normalized: &str, depth: usize) -> Option<RawModel> {
        if depth > 12 {
            return None;
        }
        let rel = format!("assets/minecraft/models/{normalized}.json");
        let bytes = self
            .read_model(&rel)
            .or_else(|| self.read_model(rel.strip_prefix("assets/minecraft/").unwrap_or(&rel)))?;
        let json: Value = serde_json::from_slice(&bytes).ok()?;
        let mut raw = if let Some(parent) = json.get("parent").and_then(Value::as_str) {
            let parent_norm = normalize_model_ref(parent);
            self.model(&parent_norm).unwrap_or_default()
        } else {
            RawModel::default()
        };
        let lower = normalized.to_ascii_lowercase();
        raw.tinted_cross |= lower.contains("tinted_cross");
        raw.cross |= lower.contains("cross");
        raw.leaves |= lower.contains("leaves");
        if let Some(textures) = json.get("textures").and_then(Value::as_object) {
            for (key, value) in textures {
                if value
                    .get("force_translucent")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    raw.forced_translucent.insert(key.clone());
                } else {
                    raw.forced_translucent.remove(key);
                }
                let text = value.as_str().map(str::to_string).or_else(|| {
                    value
                        .get("sprite")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
                if let Some(text) = text {
                    raw.textures.insert(key.clone(), text);
                }
            }
        }
        for (place, turn) in json
            .get("display")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            raw.display.insert(place.clone(), turn.clone());
        }
        if let Some(enabled) = json.get("ambientocclusion").and_then(Value::as_bool) {
            raw.ambient_occlusion = Some(enabled);
        }
        if let Some(elements) = json.get("elements").and_then(Value::as_array) {
            raw.elements = Some(elements.clone());
        }
        Some(raw)
    }

    fn read_asset_rel(&self, rels: &[String]) -> Option<Vec<u8>> {
        for root in &self.overrides {
            for rel in rels {
                if let Some(data) = root.read(rel) {
                    return Some(data);
                }
            }
        }
        for rel in rels {
            if let Some(data) = self.asset_root.read(rel) {
                return Some(data);
            }
        }
        None
    }

    fn load_colormap(&self, name: &str) -> Option<Vec<[u8; 3]>> {
        let rels = [
            format!("assets/minecraft/textures/colormap/{name}.png"),
            format!("textures/colormap/{name}.png"),
            format!("minecraft/textures/colormap/{name}.png"),
        ];
        let bytes = self.read_asset_rel(&rels)?;
        let (width, height, pixels) = decode_png_raw(&bytes)?;
        if width == 0 || height == 0 {
            return None;
        }
        let mut map = vec![[0u8; 3]; 65536];
        for y in 0..256usize {
            for x in 0..256usize {
                let sx = (x * width / 256).min(width - 1);
                let sy = (y * height / 256).min(height - 1);
                let index = (sy * width + sx) * 4;
                map[y * 256 + x] = [pixels[index], pixels[index + 1], pixels[index + 2]];
            }
        }
        Some(map)
    }

    fn read_mcmeta(&self, name: &str) -> Option<Value> {
        let rels = [
            format!("assets/minecraft/textures/block/{name}.png.mcmeta"),
            format!("assets/minecraft/textures/blocks/{name}.png.mcmeta"),
            format!("textures/block/{name}.png.mcmeta"),
            format!("textures/blocks/{name}.png.mcmeta"),
            format!("block/{name}.png.mcmeta"),
            format!("blocks/{name}.png.mcmeta"),
        ];
        let bytes = self.read_asset_rel(&rels)?;
        serde_json::from_slice(&bytes).ok()
    }

    fn tile_for_texture(&mut self, name: &str) -> Option<u16> {
        self.sprite(name).map(|sprite| sprite.tile)
    }

    fn sprite(&mut self, name: &str) -> Option<Sprite> {
        let cleaned = normalize_texture_name(name);
        if cleaned.is_empty() {
            return None;
        }
        if let Some(sprite) = self.sprites.get(&cleaned) {
            return Some(*sprite);
        }
        let mut sheet = self.load_sheet(&cleaned)?;
        let meta = self.read_mcmeta(&cleaned).unwrap_or(Value::Null);
        let mut layout = frame_layout(&meta, sheet.width, sheet.height);
        let sheet_side = cleaned.starts_with("entity/");
        let fits = |side: usize| matches!(side, 16 | 32 | 48 | 64) || side == 256 && sheet_side;
        let side = if cleaned.ends_with("_flow") { 32 } else { 16 };
        let fluid = cleaned.starts_with("water_") || cleaned.starts_with("lava_");
        if fluid && layout.size != [side; 2] || !layout.size.into_iter().all(fits) {
            sheet = shrink_frames(&sheet, &mut layout, side);
        }
        let mip = meta.get("texture");
        let strategy = mip
            .and_then(|mip| mip.get("mipmap_strategy"))
            .and_then(Value::as_str)
            .map_or(MipStrategy::Auto, MipStrategy::from_name);
        let bias = mip
            .and_then(|mip| mip.get("alpha_cutoff_bias"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let levels = ATLAS_MIP_LEVELS as usize;
        let mut chain = mip_chain(sheet, strategy, bias, levels);
        let sprite = match self.place_sprite(&frame_chain(&chain, &layout, 0)) {
            Some(sprite) => sprite,
            None => {
                let small = shrink_frames(&chain[0], &mut layout, 16);
                chain = mip_chain(small, strategy, bias, levels);
                self.place_sprite(&frame_chain(&chain, &layout, 0))?
            }
        };
        if layout.sequence.len() > 1 {
            self.animations.push(AtlasAnimation {
                tile: sprite.tile,
                size: sprite.size,
                frames: (0..layout.sequence.len())
                    .map(|frame| {
                        frame_chain(&chain, &layout, frame)
                            .into_iter()
                            .flat_map(|image| image.rgba)
                            .collect()
                    })
                    .collect(),
                frame_ms: layout.sequence.iter().map(|(_, time)| *time).collect(),
                interpolate: layout.interpolate,
                total_ms: layout.sequence.iter().map(|(_, time)| *time).sum(),
            });
        }
        self.sprites.insert(cleaned, sprite);
        self.texture_count += 1;
        Some(sprite)
    }

    fn place_sprite(&mut self, chain: &[Image]) -> Option<Sprite> {
        let size = [chain[0].width as u32, chain[0].height as u32];
        let [wide, tall] = size.map(|side| side.div_ceil(TILE_SIZE));
        let single = wide * tall == 1;
        let cells = |tile: u32| {
            (0..tall)
                .flat_map(move |row| (0..wide).map(move |col| tile + row * ATLAS_TILE_COLS + col))
        };
        let count = self.used.len() as u32;
        let tile = (if single { self.next_tile } else { 0 }..count).find(|tile| {
            tile % ATLAS_TILE_COLS + wide <= ATLAS_TILE_COLS
                && tile + (tall - 1) * ATLAS_TILE_COLS < count
                && cells(*tile).all(|cell| !self.used[cell as usize])
        })?;
        for cell in cells(tile) {
            self.used[cell as usize] = true;
        }
        if single {
            self.next_tile = tile + 1;
        }
        for (level, image) in chain.iter().enumerate() {
            let stride = (ATLAS_SIZE >> level) as usize;
            let cell = (ATLAS_CELL >> level) as usize;
            let origin_x = (tile % ATLAS_TILE_COLS) as usize * cell;
            let origin_y = (tile / ATLAS_TILE_COLS) as usize * cell;
            let source = |pixel, side| atlas_source_texel(level as u32, pixel, side);
            for y in 0..cell * tall as usize {
                for x in 0..cell * wide as usize {
                    let pixel = image.pixel(source(x, image.width), source(y, image.height));
                    let dst = ((origin_y + y) * stride + origin_x + x) * 4;
                    self.levels[level][dst..dst + 4].copy_from_slice(&pixel);
                }
            }
        }
        Some(Sprite {
            tile: tile as u16,
            size,
        })
    }

    fn read_texture_png(&self, name: &str) -> Option<Vec<u8>> {
        let own_folder = ["item/", "entity/", "particle/"];
        let rels = if own_folder.iter().any(|folder| name.starts_with(folder)) {
            [
                format!("assets/minecraft/textures/{name}.png"),
                format!("textures/{name}.png"),
            ]
        } else {
            [
                format!("assets/minecraft/textures/block/{name}.png"),
                format!("assets/minecraft/textures/blocks/{name}.png"),
            ]
        };
        for root in &self.overrides {
            for rel in &rels {
                if let Some(data) = root.read(rel) {
                    return Some(data);
                }
            }
        }
        for rel in &rels {
            if let Some(data) = self.asset_root.read(rel) {
                return Some(data);
            }
        }
        for alt in [
            format!("textures/block/{name}.png"),
            format!("textures/blocks/{name}.png"),
            format!("block/{name}.png"),
            format!("blocks/{name}.png"),
            format!("minecraft/textures/block/{name}.png"),
            format!("minecraft/textures/blocks/{name}.png"),
        ] {
            if let Some(data) = self.asset_root.read(&alt) {
                return Some(data);
            }
        }
        None
    }

    fn jar_image(&self, names: &[&str]) -> Option<Image> {
        let read = |root: &Root| {
            names.iter().find_map(|name| {
                ["assets/minecraft/textures/", "textures/", ""]
                    .iter()
                    .find_map(|base| root.read(&format!("{base}{name}.png")))
            })
        };
        let bytes = self
            .overrides
            .iter()
            .chain([&self.asset_root])
            .find_map(read)?;
        let (width, height, rgba) = decode_png_raw(&bytes)?;
        Some(Image {
            width,
            height,
            rgba,
        })
    }

    fn environment_sheet(&self) -> DetailTexture {
        let (width, height) = (224, 288);
        let mut rgba = vec![0u8; width * height * 4];
        let mut paste = |image: Option<Image>, [x, y, w, h]: [usize; 4]| {
            let Some(image) = image.map(|image| image.resampled(w, h)) else {
                return;
            };
            for (row, line) in image.rgba.chunks_exact(w * 4).enumerate() {
                let start = ((y + row) * width + x) * 4;
                rgba[start..start + w * 4].copy_from_slice(line);
            }
        };
        let sun = [
            "environment/celestial/sun",
            "environment/sun",
            "terrain/sun",
        ];
        paste(self.jar_image(&sun), [0, 0, 32, 32]);
        let phases = self.jar_image(&["environment/moon_phases", "terrain/moon_phases"]);
        for (index, name) in MOON_PHASES.iter().enumerate() {
            let own = self.jar_image(&[&format!("environment/celestial/moon/{name}")]);
            let cell = || {
                let sheet = phases.as_ref()?;
                let (w, h) = (sheet.width / 4, sheet.height / 2);
                Some(sheet.crop(index % 4 * w, index / 4 * h, w, h))
            };
            let moon = own
                .or_else(cell)
                .or_else(|| self.jar_image(&["terrain/moon"]));
            paste(moon, [0, 32 + index * 32, 32, 32]);
        }
        paste(self.jar_image(&["environment/rain"]), [32, 0, 64, 256]);
        paste(self.jar_image(&["environment/snow"]), [96, 0, 64, 256]);
        let flash = self.jar_image(&["environment/celestial/end_flash"]);
        paste(flash, [160, 0, 64, 64]);
        DetailTexture {
            width: width as u32,
            height: height as u32,
            rgba,
        }
    }

    fn load_sheet(&self, name: &str) -> Option<Image> {
        let read = |name: &str| {
            let (width, height, rgba) = decode_png_raw(&self.read_texture_png(name)?)?;
            Some(Image {
                width,
                height,
                rgba,
            })
        };
        let mut image = read(name)?;
        if drawn_without_blending(name) {
            for pixel in image.rgba.as_chunks_mut::<4>().0 {
                pixel[3] = if pixel[3] < 26 { 0 } else { 255 };
            }
        }
        Some(image)
    }

    fn load_sheets(&mut self, fonts: &[LetterSet]) -> HashMap<String, [u32; 4]> {
        let mut found = Vec::new();
        for folder in ["entity", "models/armor", "painting"] {
            for name in self.files(&format!("textures/{folder}"), ".png") {
                let path = format!("textures/{folder}/{name}.png");
                let data = self.read_asset_rel(&[format!("assets/minecraft/{path}"), path.clone()]);
                found.extend(data.map(|data| (path, data)));
            }
        }
        let mut files: Vec<&str> = fonts.iter().map(|font| font.file.as_str()).collect();
        files.push(FONT);
        files.sort_unstable();
        files.dedup();
        for path in files {
            let data = self.read_asset_rel(&[format!("assets/minecraft/{path}"), path.to_string()]);
            found.extend(data.map(|data| (path.to_string(), data)));
        }
        let decode = |files: &[(String, Vec<u8>)]| -> Vec<(String, Image)> {
            let images = files.iter().filter_map(|(path, data)| {
                let (width, height, rgba) = decode_png_raw(data)?;
                let image = Image {
                    width,
                    height,
                    rgba,
                };
                Some((path.clone(), image))
            });
            images.collect()
        };
        let share = found.len().div_ceil(8).max(1);
        let mut images: Vec<(String, Image)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = found
                .chunks(share)
                .map(|files| scope.spawn(move || decode(files)))
                .collect();
            let done = jobs.into_iter().filter_map(|job| job.join().ok());
            done.flatten().collect()
        });
        let white = Image {
            width: 16,
            height: 16,
            rgba: vec![255; 16 * 16 * 4],
        };
        images.push(("white".to_string(), white));
        let places = loop {
            let sizes: Vec<_> = images
                .iter()
                .map(|(_, image)| [image.width as u32, image.height as u32])
                .collect();
            if let Some(places) = shelve(&sizes) {
                break places;
            }
            for (_, image) in &mut images {
                *image = image.resampled((image.width / 2).max(1), (image.height / 2).max(1));
            }
        };
        let sheets = images
            .into_iter()
            .zip(places)
            .map(|((path, image), [x, y])| {
                for (row, line) in image.rgba.chunks_exact(image.width * 4).enumerate() {
                    let start = ((y as usize + row) * ATLAS_SIZE as usize + x as usize) * 4;
                    self.levels[0][start..start + line.len()].copy_from_slice(line);
                }
                (path, [x, y, image.width as u32, image.height as u32])
            });
        sheets.collect()
    }

    fn fill_sheet_levels(&mut self) {
        for level in 1..self.levels.len() {
            let (upper, lower) = self.levels.split_at_mut(level);
            let (previous, next) = (&upper[level - 1], &mut lower[0]);
            let stride = (ATLAS_SIZE >> level) as usize;
            for y in (SHEET_TOP >> level) as usize..stride {
                for x in 0..stride {
                    let at = |dx, dy| ((y * 2 + dy) * stride * 2 + x * 2 + dx) * 4;
                    let corners = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                    let alpha = corners.map(|corner| u32::from(previous[corner + 3]));
                    let whole: u32 = alpha.iter().sum();
                    let texel = (y * stride + x) * 4;
                    if whole == 0 {
                        continue;
                    }
                    for channel in 0..3 {
                        let parts = corners.iter().zip(alpha);
                        let sum: u32 = parts
                            .map(|(corner, alpha)| u32::from(previous[corner + channel]) * alpha)
                            .sum();
                        next[texel + channel] = (sum / whole) as u8;
                    }
                    next[texel + 3] = (whole / 4) as u8;
                }
            }
        }
    }

    fn read_entity_png(&self, rel: &str) -> Option<Vec<u8>> {
        let rels = [
            format!("assets/minecraft/textures/entity/{rel}"),
            format!("textures/entity/{rel}"),
            format!("entity/{rel}"),
            format!("assets/minecraft/textures/{rel}"),
            format!("textures/{rel}"),
        ];
        for root in &self.overrides {
            for path in &rels {
                if let Some(data) = root.read(path) {
                    return Some(data);
                }
            }
        }
        for path in &rels {
            if let Some(data) = self.asset_root.read(path) {
                return Some(data);
            }
        }
        None
    }
}

fn shelve(sizes: &[[u32; 2]]) -> Option<Vec<[u32; 2]>> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|at| std::cmp::Reverse(sizes[*at][1]));
    let mut places = vec![[0; 2]; sizes.len()];
    let (mut x, mut y, mut tall) = (0, SHEET_TOP, 0);
    for at in order {
        let [width, height] = sizes[at].map(|side| side.next_multiple_of(16));
        if x + width > ATLAS_SIZE {
            (x, y, tall) = (0, y + tall, 0);
        }
        if width > ATLAS_SIZE || y + height > SHEET_BOTTOM {
            return None;
        }
        places[at] = [x, y];
        x += width;
        tall = tall.max(height);
    }
    Some(places)
}

fn usual_model(json: &Value) -> Option<String> {
    let preferred = [
        "",
        "snowy=false",
        "axis=y",
        "half=bottom",
        "stage=0",
        "age=0",
        "power=0",
        "lit=false",
        "open=false",
        "waterlogged=false",
    ];
    if let Some(variants) = json.get("variants").and_then(Value::as_object) {
        let known = preferred.iter().filter_map(|key| variants.get(*key));
        return known.chain(variants.values()).find_map(first_model);
    }
    let parts = json.get("multipart").and_then(Value::as_array);
    let mut parts = parts.into_iter().flatten();
    parts.find_map(|part| part.get("apply").and_then(first_model))
}

fn first_model(value: &Value) -> Option<String> {
    model_options(value)
        .into_iter()
        .next()
        .map(|reference| reference.name)
}

fn frame_layout(meta: &Value, width: usize, height: usize) -> FrameLayout {
    let still = FrameLayout {
        size: [width, height],
        sequence: vec![(0, 50)],
        interpolate: false,
    };
    let Some(animation) = meta.get("animation").and_then(Value::as_object) else {
        return still;
    };
    let side = |key: &str| {
        animation
            .get(key)
            .and_then(Value::as_u64)
            .map(|value| value as usize)
    };
    let square = width.min(height);
    let (frame_width, frame_height) = match (side("width"), side("height")) {
        (Some(wide), Some(tall)) => (wide, tall),
        (Some(wide), None) => (wide, height),
        (None, Some(tall)) => (width, tall),
        (None, None) => (square, square),
    };
    let size = [frame_width.clamp(1, width), frame_height.clamp(1, height)];
    let frame_count = (width / size[0]) * (height / size[1]);
    let duration = |value: Option<&Value>| {
        value
            .and_then(Value::as_u64)
            .map(|time| time.max(1).saturating_mul(50) as u32)
    };
    let default_time = duration(animation.get("frametime")).unwrap_or(50);
    let mut sequence: Vec<(usize, u32)> = animation
        .get("frames")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let index = entry.as_u64().or_else(|| entry.get("index")?.as_u64())?;
            let time = duration(entry.get("time")).unwrap_or(default_time);
            Some((index as usize % frame_count, time))
        })
        .collect();
    if sequence.is_empty() {
        sequence = (0..frame_count)
            .map(|index| (index, default_time))
            .collect();
    }
    FrameLayout {
        size,
        sequence,
        interpolate: animation
            .get("interpolate")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

fn frame_chain(chain: &[Image], layout: &FrameLayout, frame: usize) -> Vec<Image> {
    let [width, height] = layout.size;
    let columns = (chain[0].width / width).max(1);
    let index = layout.sequence[frame].0;
    let (x, y) = (index % columns * width, index / columns * height);
    chain
        .iter()
        .enumerate()
        .map(|(level, image)| {
            image.crop(
                x >> level,
                y >> level,
                (width >> level).max(1),
                (height >> level).max(1),
            )
        })
        .collect()
}

fn shrink_frames(sheet: &Image, layout: &mut FrameLayout, side: usize) -> Image {
    let [width, height] = layout.size;
    let columns = (sheet.width / width).max(1);
    let count = columns * (sheet.height / height).max(1);
    let mut out = Image {
        width: side,
        height: side * count,
        rgba: Vec::with_capacity(side * side * count * 4),
    };
    for index in 0..count {
        let frame = sheet.crop(
            index % columns * width,
            index / columns * height,
            width,
            height,
        );
        out.rgba
            .extend_from_slice(&frame.resampled(side, side).rgba);
    }
    layout.size = [side, side];
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_flow_frames_are_scaled_to_the_size_the_mesher_expects() {
        let sheet = Image {
            width: 64,
            height: 128,
            rgba: [10, 20, 30, 255].repeat(64 * 128),
        };
        let mut layout = FrameLayout {
            size: [64, 64],
            sequence: vec![(0, 100), (1, 100)],
            interpolate: false,
        };
        let small = shrink_frames(&sheet, &mut layout, 32);
        assert_eq!((small.width, small.height), (32, 64));
        let frame = &frame_chain(&[small], &layout, 1)[0];
        assert_eq!((frame.width, frame.height), (32, 32));
        assert_eq!(frame.pixel(31, 31), [10, 20, 30, 255]);
    }
}
