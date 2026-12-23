use super::*;

struct ItemChoice {
    model: String,
    special: Option<String>,
}

fn select_item_choice(value: &Value, active: bool, progress: f32) -> Option<ItemChoice> {
    let raw_kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    let kind = raw_kind.strip_prefix("minecraft:").unwrap_or(raw_kind);
    match kind {
        "model" => value
            .get("model")
            .and_then(Value::as_str)
            .map(|model| ItemChoice {
                model: model.to_string(),
                special: None,
            }),
        "condition" => {
            let property = value.get("property").and_then(Value::as_str).unwrap_or("");
            let state = if property.contains("display_context") {
                false
            } else {
                active
            };
            let branch = if state { "on_true" } else { "on_false" };
            value
                .get(branch)
                .and_then(|branch| select_item_choice(branch, active, progress))
        }
        "range_dispatch" => {
            let mut chosen = None;
            if let Some(entries) = value.get("entries").and_then(Value::as_array) {
                let mut threshold = f32::NEG_INFINITY;
                for entry in entries {
                    let value = entry
                        .get("threshold")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0) as f32;
                    if progress >= value && value >= threshold {
                        threshold = value;
                        chosen = entry.get("model");
                    }
                }
            }
            chosen
                .or_else(|| value.get("fallback"))
                .and_then(|branch| select_item_choice(branch, active, progress))
        }
        "select" => {
            let property = value.get("property").and_then(Value::as_str).unwrap_or("");
            let mut chosen = None;
            if property.contains("display_context")
                && let Some(cases) = value.get("cases").and_then(Value::as_array)
            {
                for case in cases {
                    let matches = match case.get("when") {
                        Some(Value::String(name)) => name == "thirdperson",
                        Some(Value::Array(names)) => names
                            .iter()
                            .any(|name| name.as_str() == Some("thirdperson")),
                        _ => false,
                    };
                    if matches {
                        chosen = case.get("model");
                        break;
                    }
                }
            }
            chosen
                .or_else(|| value.get("fallback"))
                .and_then(|branch| select_item_choice(branch, active, progress))
        }
        "special" => {
            let model = value.get("base").and_then(Value::as_str)?.to_string();
            let special = value
                .get("model")
                .and_then(|model| model.get("type"))
                .and_then(Value::as_str)
                .map(|kind| kind.strip_prefix("minecraft:").unwrap_or(kind).to_string());
            Some(ItemChoice { model, special })
        }
        _ => item_definition_model(value).map(|model| ItemChoice {
            model: model.to_string(),
            special: None,
        }),
    }
}

fn collect_item_thresholds(value: &Value, out: &mut Vec<f32>) {
    if let Some(entries) = value.get("entries").and_then(Value::as_array) {
        for entry in entries {
            if let Some(threshold) = entry.get("threshold").and_then(Value::as_f64) {
                out.push(threshold as f32);
            }
            if let Some(model) = entry.get("model") {
                collect_item_thresholds(model, out);
            }
        }
    }
    for key in ["on_true", "on_false", "fallback"] {
        if let Some(branch) = value.get(key) {
            collect_item_thresholds(branch, out);
        }
    }
}

fn item_definition_model(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) => {
            if let Some(model) = map.get("model").and_then(Value::as_str) {
                return Some(model);
            }
            if let Some(base) = map.get("base").and_then(Value::as_str) {
                return Some(base);
            }
            map.values().find_map(item_definition_model)
        }
        Value::Array(items) => items.iter().find_map(item_definition_model),
        _ => None,
    }
}

pub(super) struct AnimationFrames {
    frames: Vec<Vec<u8>>,
    frame_ms: Vec<u32>,
    interpolate: bool,
    total_ms: u32,
}

#[derive(Clone, Default)]
pub(super) struct RawModel {
    pub(super) special: Option<String>,
    pub(super) textures: HashMap<String, String>,
    pub(super) elements: Option<Vec<Value>>,
    pub(super) display: HashMap<String, Value>,
    pub(super) cross: bool,
    pub(super) tinted_cross: bool,
    pub(super) leaves: bool,
    pub(super) translucent: bool,
}

pub(super) struct Builder {
    asset_root: Root,
    model_root: Option<Root>,
    overrides: Vec<Root>,
    atlas: Vec<u8>,
    next_tile: u32,
    tiles: HashMap<String, u16>,
    appearances: HashMap<String, BlockAppearance>,
    blockstates: HashMap<String, Value>,
    model_cache: HashMap<String, Option<RawModel>>,
    item_models: HashMap<String, RawModel>,
    item_pull_models: HashMap<String, Vec<(f32, RawModel)>>,
    item_charge_models: HashMap<String, Vec<(u8, RawModel)>>,
    texture_count: u32,
    source: String,
    has_models: bool,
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
            atlas: vec![0u8; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize],
            next_tile: 1,
            tiles: HashMap::new(),
            appearances: HashMap::new(),
            blockstates: HashMap::new(),
            model_cache: HashMap::new(),
            item_models: HashMap::new(),
            item_pull_models: HashMap::new(),
            item_charge_models: HashMap::new(),
            texture_count: 0,
            source,
            has_models: false,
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

    fn list_blockstates(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut roots: Vec<&Root> = self.overrides.iter().collect();
        roots.push(&self.asset_root);
        if let Some(root) = &self.model_root {
            roots.push(root);
        }
        for root in roots {
            for entry in root.list("assets/minecraft/blockstates/") {
                if let Some(rest) = entry.strip_prefix("assets/minecraft/blockstates/")
                    && let Some(name) = rest.strip_suffix(".json")
                    && !name.contains('/')
                {
                    names.push(name.to_string());
                }
            }
            for entry in root.list("blockstates/") {
                if let Some(rest) = entry.strip_prefix("blockstates/")
                    && let Some(name) = rest.strip_suffix(".json")
                    && !name.contains('/')
                {
                    names.push(name.to_string());
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    pub(super) fn build(&mut self) -> Option<Arc<BlockTextures>> {
        self.grass_colormap = self.load_colormap("grass");
        self.foliage_colormap = self.load_colormap("foliage");
        self.dry_foliage_colormap = self.load_colormap("dry_foliage");
        self.fill_tile(0, &[255u8; TILE_SIZE as usize * TILE_SIZE as usize * 4]);
        let states = self.list_blockstates();
        self.has_models = !states.is_empty();
        if self.has_models {
            for block in &states {
                let rel = format!("assets/minecraft/blockstates/{block}.json");
                let bytes = self
                    .read_model(&rel)
                    .or_else(|| self.read_model(&format!("blockstates/{block}.json")));
                let Some(bytes) = bytes else {
                    continue;
                };
                let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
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
                let appearance = self.resolve_block(block);
                if appearance != BlockAppearance::default() {
                    self.appearances.insert(block.clone(), appearance);
                }
            }
            self.load_item_models();
        } else {
            self.load_legacy_tiles();
        }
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
        for name in [
            "env_sun",
            "env_end_sky",
            "env_end_flash",
            "env_end_portal",
            "env_end_gateway_beam",
            "env_beacon_beam",
            "env_conduit_wind",
            "env_campfire_fire",
            "env_smoke",
            "env_rain",
            "env_snow",
            "env_clouds",
            "env_moon_new_moon",
            "env_moon_waxing_crescent",
            "env_moon_first_quarter",
            "env_moon_waxing_gibbous",
            "env_moon_full_moon",
            "env_moon_waning_gibbous",
            "env_moon_third_quarter",
            "env_moon_waning_crescent",
        ] {
            let _ = self.tile_for_texture(name);
        }
        if self.next_tile <= 1 {
            return None;
        }
        let (entity_mask, entity_tall_mask) = self.load_entity_textures();
        let equipment_mask = self.load_equipment_textures();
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
        let end_sky = self
            .read_texture_png("env_end_sky")
            .and_then(|bytes| decode_png_raw(&bytes))
            .map(|(width, height, rgba)| DetailTexture {
                width: width as u32,
                height: height as u32,
                rgba,
            });
        let fx = self
            .read_texture_png("env_end_portal")
            .and_then(|bytes| decode_png_raw(&bytes))
            .map(|(width, height, rgba)| DetailTexture {
                width: width as u32,
                height: height as u32,
                rgba,
            });
        let clouds = self
            .read_texture_png("env_clouds")
            .and_then(|bytes| decode_png_raw(&bytes))
            .map(|(width, height, rgba)| DetailTexture {
                width: width as u32,
                height: height as u32,
                rgba,
            });
        let mut celestial_rgba = Vec::new();
        let mut push_celestial = |name: &str| {
            let pixels = self
                .read_texture_png(name)
                .and_then(|bytes| decode_png_raw(&bytes))
                .filter(|(width, height, rgba)| {
                    *width == 32 && *height == 32 && rgba.len() >= 32 * 32 * 4
                })
                .map(|(_, _, rgba)| rgba[..32 * 32 * 4].to_vec())
                .unwrap_or_else(|| vec![0u8; 32 * 32 * 4]);
            celestial_rgba.extend_from_slice(&pixels);
        };
        push_celestial("env_sun");
        for name in [
            "env_moon_full_moon",
            "env_moon_waning_gibbous",
            "env_moon_third_quarter",
            "env_moon_waning_crescent",
            "env_moon_new_moon",
            "env_moon_waxing_crescent",
            "env_moon_first_quarter",
            "env_moon_waxing_gibbous",
        ] {
            push_celestial(name);
        }
        let celestial = DetailTexture {
            width: 32,
            height: 32 * 9,
            rgba: celestial_rgba,
        };
        let mip_levels = build_mip_levels(&self.atlas, ATLAS_SIZE);
        let white_u = (ATLAS_PAD as f32 + TILE_SIZE as f32 * 0.5) / ATLAS_SIZE as f32;
        let white_v = white_u;
        let layer_tiles = [
            self.tile_for_texture("env_end_gateway_beam").unwrap_or(0),
            self.tile_for_texture("env_beacon_beam").unwrap_or(0),
            self.tile_for_texture("env_conduit_wind").unwrap_or(0),
            self.tile_for_texture("env_smoke").unwrap_or(0),
        ];
        let atlas = AtlasImage {
            id: NEXT_ATLAS_ID.fetch_add(1, Ordering::Relaxed),
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
            mip_levels,
            tile_size: TILE_SIZE,
            cell_size: ATLAS_CELL,
            tile_cols: 2048 / ATLAS_CELL,
            pad: ATLAS_PAD,
            tile_count: self.next_tile,
            white_uv: [white_u, white_v],
            source: self.source.clone(),
            texture_count: self.texture_count,
            entity_mask,
            entity_tall_mask,
            equipment_mask,
            animations: std::mem::take(&mut self.animations),
            layer_tiles,
            end_sky,
            fx,
            clouds,
            celestial: Some(celestial),
        };
        let textures = Arc::new(BlockTextures {
            atlas,
            appearances: std::mem::take(&mut self.appearances),
            states: std::mem::take(&mut self.blockstates),
            defs: self.model_cache.clone(),
            item_models: std::mem::take(&mut self.item_models),
            item_pull_models: std::mem::take(&mut self.item_pull_models),
            item_charge_models: std::mem::take(&mut self.item_charge_models),
            tiles: self.tiles.clone(),
            state_cache: Mutex::new(HashMap::new()),
            source: self.source.clone(),
            texture_count: self.texture_count,
            player_default_wide,
            player_default_slim,
            grass_colormap: self.grass_colormap.take(),
            foliage_colormap: self.foliage_colormap.take(),
            dry_foliage_colormap: self.dry_foliage_colormap.take(),
            legacy: !self.has_models,
        });
        mcseedr_core::install_item_models(
            textures.item_models_by_code(),
            textures.item_pull_models_by_code(),
            textures.item_charge_models_by_code(),
        );
        mcseedr_core::install_block_models(textures.block_models_by_code());
        Some(textures)
    }

    fn load_legacy_tiles(&mut self) {
        let mut names = Vec::new();
        for prefix in [
            "assets/minecraft/textures/blocks/",
            "assets/minecraft/textures/block/",
            "textures/blocks/",
            "textures/block/",
            "blocks/",
            "block/",
        ] {
            for path in self.asset_root.list(prefix) {
                let file = path.rsplit('/').next().unwrap_or(&path);
                if let Some(stem) = file.strip_suffix(".png") {
                    names.push(stem.to_string());
                }
            }
        }
        names.sort();
        names.dedup();
        for name in names {
            let _ = self.tile_for_texture(&name);
        }
    }

    fn load_item_models(&mut self) {
        let mut ids: Vec<String> = Vec::new();
        let mut roots: Vec<&Root> = self.overrides.iter().collect();
        roots.push(&self.asset_root);
        if let Some(root) = &self.model_root {
            roots.push(root);
        }
        for root in roots {
            for entry in root.list("assets/minecraft/items/") {
                if let Some(name) = entry
                    .strip_prefix("assets/minecraft/items/")
                    .and_then(|rest| rest.strip_suffix(".json"))
                {
                    ids.push(name.to_string());
                }
            }
            for entry in root.list("items/") {
                if let Some(name) = entry
                    .strip_prefix("items/")
                    .and_then(|rest| rest.strip_suffix(".json"))
                {
                    ids.push(name.to_string());
                }
            }
        }
        ids.sort();
        ids.dedup();
        for id in ids {
            let rels = [
                format!("assets/minecraft/items/{id}.json"),
                format!("items/{id}.json"),
            ];
            let Some(bytes) = rels.iter().find_map(|rel| self.read_model(rel)) else {
                continue;
            };
            let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            let Some(root) = json.get("model") else {
                continue;
            };
            if let Some(choice) = select_item_choice(root, false, 0.0)
                && let Some(raw) = self.load_item_choice(choice)
            {
                self.item_models.insert(id.clone(), raw);
            }
            let mut thresholds = Vec::new();
            collect_item_thresholds(root, &mut thresholds);
            thresholds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            thresholds.dedup_by(|a, b| (*a - *b).abs() < 0.0001);
            thresholds.insert(0, 0.0);
            let mut pulls = Vec::new();
            for progress in thresholds {
                if let Some(choice) = select_item_choice(root, true, progress)
                    && let Some(raw) = self.load_item_choice(choice)
                    && pulls
                        .last()
                        .map(|(_, last): &(f32, RawModel)| {
                            last.textures != raw.textures || last.elements != raw.elements
                        })
                        .unwrap_or(true)
                {
                    pulls.push((progress, raw));
                }
            }
            if !pulls.is_empty() {
                self.item_pull_models.insert(id.clone(), pulls);
            }
            let mut charged = Vec::new();
            if let Some(cases) = root
                .get("cases")
                .or_else(|| {
                    root.get("fallback")
                        .and_then(|fallback| fallback.get("cases"))
                })
                .and_then(Value::as_array)
            {
                for case in cases {
                    let kind = match case.get("when") {
                        Some(Value::String(name)) if name == "arrow" => 1u8,
                        Some(Value::String(name)) if name == "rocket" => 2u8,
                        _ => continue,
                    };
                    if let Some(model) = case.get("model")
                        && let Some(choice) = select_item_choice(model, false, 0.0)
                        && let Some(raw) = self.load_item_choice(choice)
                    {
                        charged.push((kind, raw));
                    }
                }
            }
            if !charged.is_empty() {
                self.item_charge_models.insert(id, charged);
            }
        }
    }

    fn load_item_choice(&mut self, choice: ItemChoice) -> Option<RawModel> {
        let mut raw = self.model(&normalize_model_ref(&choice.model))?;
        if let Some(special) = choice.special {
            let texture = match special.as_str() {
                "shield" => "entity/shield/shield_base",
                "trident" => "entity/trident/trident",
                _ => "",
            };
            if !texture.is_empty() {
                raw.textures
                    .insert("layer0".to_string(), texture.to_string());
            }
            raw.special = Some(special);
        }
        self.preload_model_tiles(&raw);
        Some(raw)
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

    fn resolve_block(&mut self, block: &str) -> BlockAppearance {
        if block == "seagrass"
            && let Some(tile) = self.tile_for_texture("seagrass")
        {
            return BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            };
        }
        let Some(model_ref) = self.blockstate_model(block) else {
            return self.fallback_block(block);
        };
        if block == "tall_seagrass" {
            let texture = if model_ref.contains("top") {
                "tall_seagrass_top"
            } else {
                "tall_seagrass_bottom"
            };
            if let Some(tile) = self.tile_for_texture(texture) {
                return BlockAppearance {
                    face_tiles: [0; 6],
                    plant_tile: tile,
                    cube: false,
                };
            }
        }
        let Some(model) = self.model(&model_ref) else {
            return self.fallback_block(block);
        };
        if model.cross && !self.has_cube_element(&model) {
            let texture = model.textures.get("cross").cloned().or_else(|| {
                model
                    .textures
                    .iter()
                    .min_by(|left, right| left.0.cmp(right.0))
                    .map(|(_, value)| value.clone())
            });
            let Some(texture) = texture else {
                return self.fallback_block(block);
            };
            let Some(tile) = self.tile_for_texture(&normalize_texture(&texture)) else {
                return self.fallback_block(block);
            };
            return BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            };
        }
        if self.has_cube_element(&model) {
            let order = ["east", "west", "up", "down", "south", "north"];
            let mut face_tiles = [0u16; 6];
            if let Some(elements) = model.elements.as_ref() {
                for element in elements {
                    let Some(faces) = element.get("faces").and_then(Value::as_object) else {
                        continue;
                    };
                    for (index, dir) in order.iter().enumerate() {
                        if face_tiles[index] != 0 {
                            continue;
                        }
                        let Some(texture) = faces
                            .get(*dir)
                            .and_then(|face| face.get("texture"))
                            .and_then(Value::as_str)
                        else {
                            continue;
                        };
                        let Some(resolved) = resolve_ref(&model, texture) else {
                            continue;
                        };
                        if let Some(tile) = self.tile_for_texture(&normalize_texture(&resolved)) {
                            face_tiles[index] = tile;
                        }
                    }
                }
            }
            if face_tiles.iter().all(|tile| *tile != 0) {
                return BlockAppearance {
                    face_tiles,
                    plant_tile: 0,
                    cube: true,
                };
            }
        }
        self.fallback_block(block)
    }

    fn fallback_block(&mut self, block: &str) -> BlockAppearance {
        if self.has_models {
            return BlockAppearance::default();
        }
        if let Some(tile) = self.tile_for_texture(block) {
            return BlockAppearance {
                face_tiles: [tile; 6],
                plant_tile: 0,
                cube: true,
            };
        }
        let side_name = format!("{block}_side");
        if let Some(side) = self.tile_for_texture(&side_name) {
            let top = self
                .tile_for_texture(&format!("{block}_top"))
                .unwrap_or(side);
            let bottom = self
                .tile_for_texture(&format!("{block}_bottom"))
                .unwrap_or(top);
            return BlockAppearance {
                face_tiles: [side, side, top, bottom, side, side],
                plant_tile: 0,
                cube: true,
            };
        }
        if let Some(side) = self.tile_for_texture(&format!("{block}_log")) {
            let top = self
                .tile_for_texture(&format!("{block}_log_top"))
                .unwrap_or(side);
            return BlockAppearance {
                face_tiles: [side, side, top, top, side, side],
                plant_tile: 0,
                cube: true,
            };
        }
        if let Some(tile) = self.tile_for_texture(&format!("{block}_cross")) {
            return BlockAppearance {
                face_tiles: [0; 6],
                plant_tile: tile,
                cube: false,
            };
        }
        BlockAppearance::default()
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

    fn blockstate_model(&self, block: &str) -> Option<String> {
        let rel = format!("assets/minecraft/blockstates/{block}.json");
        let bytes = self
            .read_model(&rel)
            .or_else(|| self.read_model(&format!("blockstates/{block}.json")))?;
        let json: Value = serde_json::from_slice(&bytes).ok()?;
        if let Some(variants) = json.get("variants").and_then(Value::as_object) {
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
            for key in preferred {
                if let Some(value) = variants.get(key)
                    && let Some(model) = pick_model(value)
                {
                    return Some(model);
                }
            }
            for (_, value) in variants {
                if let Some(model) = pick_model(value) {
                    return Some(model);
                }
            }
        }
        if let Some(parts) = json.get("multipart").and_then(Value::as_array) {
            for part in parts {
                if let Some(apply) = part.get("apply")
                    && let Some(model) = pick_model(apply)
                {
                    return Some(model);
                }
            }
        }
        None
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
                    raw.translucent = true;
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
        if let Some(env) = environment_texture_path(name) {
            let rels = [
                format!("assets/minecraft/textures/{env}.png.mcmeta"),
                format!("textures/{env}.png.mcmeta"),
                format!("{env}.png.mcmeta"),
            ];
            let bytes = self.read_asset_rel(&rels)?;
            return serde_json::from_slice(&bytes).ok();
        }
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

    fn load_animation_frames(&self, name: &str) -> Option<AnimationFrames> {
        let meta = self.read_mcmeta(name)?;
        let animation = meta.get("animation")?.as_object()?;
        let bytes = self.read_texture_png(name)?;
        let (width, height, pixels) = decode_png_raw(&bytes)?;
        if width == 0 || height == 0 {
            return None;
        }
        let frame_width = animation
            .get("width")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(width)
            .clamp(1, width);
        let frame_height = animation
            .get("height")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(frame_width)
            .clamp(1, height);
        let columns = (width / frame_width).max(1);
        let rows = (height / frame_height).max(1);
        let frame_count = columns * rows;
        if frame_count <= 1 {
            return None;
        }
        let frametime = animation
            .get("frametime")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1)
            .saturating_mul(50) as u32;
        let interpolate = animation
            .get("interpolate")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut sequence: Vec<(usize, u32)> = Vec::new();
        if let Some(frames) = animation.get("frames").and_then(Value::as_array) {
            for entry in frames {
                if let Some(index) = entry.as_u64() {
                    sequence.push(((index as usize) % frame_count, frametime));
                } else if let Some(object) = entry.as_object() {
                    let index = object.get("index").and_then(Value::as_u64).unwrap_or(0) as usize
                        % frame_count;
                    let time = object
                        .get("time")
                        .and_then(Value::as_u64)
                        .map(|value| value.max(1).saturating_mul(50) as u32)
                        .unwrap_or(frametime);
                    sequence.push((index, time));
                }
            }
        }
        if sequence.is_empty() {
            sequence = (0..frame_count).map(|index| (index, frametime)).collect();
        }
        let fluid_texture = matches!(
            name,
            "water_still" | "water_flow" | "lava_still" | "lava_flow"
        );
        let mut frames = Vec::with_capacity(sequence.len());
        let mut frame_ms = Vec::with_capacity(sequence.len());
        let mut total_ms = 0u32;
        for (index, duration) in sequence {
            let col = index % columns;
            let row = index / columns;
            let ox = col * frame_width;
            let oy = row * frame_height;
            let mut out = vec![0u8; TILE_SIZE as usize * TILE_SIZE as usize * 4];
            for ty in 0..TILE_SIZE as usize {
                for tx in 0..TILE_SIZE as usize {
                    let sx = ox + ((tx * frame_width / TILE_SIZE as usize).min(frame_width - 1));
                    let sy = oy + ((ty * frame_height / TILE_SIZE as usize).min(frame_height - 1));
                    let src = (sy * width + sx) * 4;
                    let dst = (ty * TILE_SIZE as usize + tx) * 4;
                    out[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
                }
            }
            normalize_texture_alpha(&mut out, fluid_texture, texture_keeps_alpha(name));
            frames.push(out);
            frame_ms.push(duration);
            total_ms = total_ms.saturating_add(duration);
        }
        if total_ms == 0 {
            return None;
        }
        Some(AnimationFrames {
            frames,
            frame_ms,
            interpolate,
            total_ms,
        })
    }

    fn tile_for_texture(&mut self, name: &str) -> Option<u16> {
        let cleaned = normalize_texture_name(name);
        if cleaned.is_empty() {
            return None;
        }
        if let Some(tile) = self.tiles.get(&cleaned) {
            return Some(*tile);
        }
        let animation = self.load_animation_frames(&cleaned);
        let pixels = match &animation {
            Some(animation) => animation.frames[0].clone(),
            None => self.load_texture_pixels(&cleaned)?,
        };
        let tile = self.next_tile;
        let cell = ATLAS_CELL;
        let cols = 2048 / cell;
        let max_tiles = cols * (ENTITY_ATLAS_BASE_Y / cell);
        if tile >= max_tiles {
            return None;
        }
        self.fill_tile(tile, &pixels);
        if let Some(animation) = animation {
            self.animations.push(AtlasAnimation {
                tile: tile as u16,
                frames: animation.frames,
                frame_ms: animation.frame_ms,
                interpolate: animation.interpolate,
                total_ms: animation.total_ms,
            });
        }
        self.tiles.insert(cleaned, tile as u16);
        self.next_tile += 1;
        self.texture_count += 1;
        Some(tile as u16)
    }

    fn read_texture_png(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(env) = environment_texture_path(name) {
            let rels = [
                format!("assets/minecraft/textures/{env}.png"),
                format!("textures/{env}.png"),
                format!("{env}.png"),
            ];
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
            return None;
        }
        let rels = if let Some(item) = name.strip_prefix("item/") {
            vec![
                format!("assets/minecraft/textures/item/{item}.png"),
                format!("textures/item/{item}.png"),
            ]
        } else if let Some(entity) = name.strip_prefix("entity/") {
            vec![
                format!("assets/minecraft/textures/entity/{entity}.png"),
                format!("textures/entity/{entity}.png"),
            ]
        } else {
            vec![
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

    fn load_texture_pixels(&mut self, name: &str) -> Option<Vec<u8>> {
        let mut pixels = if name == "grass_side" {
            let base = self.decode_texture(name);
            let overlay = self.decode_texture("grass_side_overlay");
            match (base, overlay) {
                (Some(mut base), Some(overlay)) => {
                    for index in 0..TILE_SIZE as usize * TILE_SIZE as usize {
                        let alpha = overlay[index * 4 + 3] as f32 / 255.0;
                        if alpha <= 0.0 {
                            continue;
                        }
                        for channel in 0..3 {
                            let tinted = overlay[index * 4 + channel] as f32
                                * DEFAULT_GRASS_TINT[channel] as f32
                                / 255.0;
                            base[index * 4 + channel] =
                                (base[index * 4 + channel] as f32 * (1.0 - alpha) + tinted * alpha)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                        }
                    }
                    base
                }
                (Some(base), None) => base,
                (None, _) => self.decode_texture(name)?,
            }
        } else {
            self.decode_texture(name)?
        };
        let fluid_texture = matches!(
            name,
            "water_still" | "water_flow" | "lava_still" | "lava_flow"
        );
        normalize_texture_alpha(&mut pixels, fluid_texture, texture_keeps_alpha(name));
        Some(pixels)
    }

    fn decode_texture(&self, name: &str) -> Option<Vec<u8>> {
        let bytes = self.read_texture_png(name)?;
        decode_png(&bytes, TILE_SIZE as usize)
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

    fn load_entity_textures(&mut self) -> ([u128; 4], [u128; 4]) {
        let size = ENTITY_ATLAS_SIZE as usize;
        let mut mask = [0u128; 4];
        let mut tall_mask = [0u128; 4];
        let overlays: [(usize, &str); 10] = [
            (7, "villager/type/plains.png"),
            (12, "enderman/enderman_eyes.png"),
            (13, "spider/spider_eyes.png"),
            (49, "zombie/drowned_outer_layer.png"),
            (51, "skeleton/stray_overlay.png"),
            (54, "wither/wither_armor.png"),
            (62, "warden/warden_bioluminescent_layer.png"),
            (66, "equipment/llama_body/trader_llama.png"),
            (74, "zombie_villager/type/plains.png"),
            (89, "skeleton/bogged_overlay.png"),
        ];
        for (slot, paths) in ENTITY_PATHS.iter().enumerate() {
            let Some(bytes) = paths.iter().find_map(|path| self.read_entity_png(path)) else {
                continue;
            };
            let Some((mut pixels, _, height)) = decode_png_fit(&bytes, size) else {
                continue;
            };
            for (overlay_slot, overlay_path) in overlays {
                if overlay_slot != slot {
                    continue;
                }
                if let Some(overlay_bytes) = self.read_entity_png(overlay_path)
                    && let Some((overlay, _, _)) = decode_png_fit(&overlay_bytes, size)
                {
                    pixels = composite_overlay(&pixels, &overlay);
                }
            }
            if slot == 57 {
                pixels = tropical_composite(&pixels, None, [235, 130, 45], [245, 245, 245]);
            }
            let origin_x = (slot % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
            mask[slot / 128] |= 1u128 << (slot % 128);
            if height > 32 {
                tall_mask[slot / 128] |= 1u128 << (slot % 128);
            }
        }
        for (slot, path) in SPECIAL_ENTITY_PATHS {
            let Some(bytes) = self.read_entity_png(path) else {
                continue;
            };
            let Some((pixels, _, _)) = decode_png_fit(&bytes, size) else {
                continue;
            };
            let origin_x = (slot as usize % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot as usize / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
            mask[slot as usize / 128] |= 1u128 << (slot % 128);
        }
        for (slot, path) in crate::textures::entities::extra_entity_slots() {
            let col = (slot - 128) % 32;
            let row = (slot - 128) / 32;
            let origin_x = col as usize * size;
            let origin_y = mcseedr_core::ENTITY_ATLAS_EXTRA_BASE_Y as usize + row as usize * size;
            let Some(bytes) = self.read_entity_png(path) else {
                eprintln!("missing extra entity texture slot {slot}: {path}");
                continue;
            };
            let Some((pixels, _, height)) = decode_png_fit(&bytes, size) else {
                eprintln!("missing extra entity texture slot {slot}: {path} decode failed");
                continue;
            };
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
            mask[slot as usize / 128] |= 1u128 << (slot % 128);
            if height > 32 {
                tall_mask[slot as usize / 128] |= 1u128 << (slot % 128);
            }
        }
        for (index, name) in mcseedr_core::BANNER_PATTERNS.iter().enumerate() {
            let path = format!("banner/{name}.png");
            let Some(bytes) = self.read_entity_png(&path) else {
                continue;
            };
            let Some((pixels, _, _)) = decode_png_fit(&bytes, size) else {
                continue;
            };
            let slot = mcseedr_core::BANNER_PATTERN_SLOT_BASE as usize + index;
            let origin_x = (slot % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
        }
        if let Some(bytes) = self.read_entity_png("banner/banner_base.png")
            && let Some((pixels, _, _)) = decode_png_fit(&bytes, size)
        {
            let slot = mcseedr_core::BANNER_POLE_SLOT as usize;
            let origin_x = (slot % 32) * size;
            let origin_y = ENTITY_ATLAS_BASE_Y as usize + (slot / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
        }
        (mask, tall_mask)
    }

    fn load_equipment_textures(&mut self) -> u128 {
        let size = EQUIPMENT_ATLAS_SIZE as usize;
        let mut mask = 0u128;
        for (slot, path) in EQUIPMENT_PATHS.iter().enumerate() {
            let Some(bytes) = self.read_entity_png(path) else {
                continue;
            };
            let Some((pixels, _, _)) = decode_png_fit(&bytes, size) else {
                continue;
            };
            let origin_x = (slot % 32) * size;
            let origin_y = EQUIPMENT_ATLAS_BASE_Y as usize + (slot / 32) * size;
            for y in 0..size {
                let dst = ((origin_y + y) * ATLAS_SIZE as usize + origin_x) * 4;
                let src = y * size * 4;
                self.atlas[dst..dst + size * 4].copy_from_slice(&pixels[src..src + size * 4]);
            }
            mask |= 1u128 << slot;
        }
        mask
    }

    fn fill_tile(&mut self, tile: u32, pixels: &[u8]) {
        let cell = ATLAS_CELL as usize;
        let pad = ATLAS_PAD as usize;
        let size = TILE_SIZE as usize;
        let cols = (2048 / ATLAS_CELL) as usize;
        let col = tile as usize % cols;
        let row = tile as usize / cols;
        let origin_x = col * cell;
        let origin_y = row * cell;
        for cy in 0..cell {
            for cx in 0..cell {
                let sx = (cx as i32 - pad as i32).clamp(0, size as i32 - 1) as usize;
                let sy = (cy as i32 - pad as i32).clamp(0, size as i32 - 1) as usize;
                let src = (sy * size + sx) * 4;
                let dst = ((origin_y + cy) * ATLAS_SIZE as usize + origin_x + cx) * 4;
                self.atlas[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
            }
        }
    }
}
