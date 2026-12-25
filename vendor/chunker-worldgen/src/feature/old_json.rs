//! Feature JSON of older releases in the form of the newest one. What an old feature had as plain code
//! and a new one has as a field is filled in with the value of the old code.

use serde_json::{Map, Value, json};

pub fn normalize(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        Value::Object(map) => {
            let mut o = map.clone();
            if o.get("type").is_some_and(Value::is_string)
                && let Some(Value::Object(config)) = o.remove("config")
            {
                for (k, v) in config {
                    o.entry(k).or_insert(v);
                }
            }
            for v in o.values_mut() {
                *v = normalize(v);
            }
            upgrade(&mut o);
            Value::Object(o)
        }
        other => other.clone(),
    }
}

fn blocks(names: &[&str]) -> Value {
    json!({"type": "matching_blocks", "blocks": names})
}

fn tag(name: &str) -> Value {
    json!({"type": "matching_block_tag", "tag": name})
}

fn not(predicate: Value) -> Value {
    json!({"type": "not", "predicate": predicate})
}

fn any_of(predicates: &[Value]) -> Value {
    json!({"type": "any_of", "predicates": predicates})
}

fn rule(if_true: Value, then: Value) -> Value {
    json!({"type": "rule_based", "rules": [{"if_true": if_true, "then": then}]})
}

fn rename(o: &mut Map<String, Value>, old: &str, new: &str) {
    if let Some(v) = o.remove(old) {
        o.insert(new.to_owned(), v);
    }
}

fn upgrade(o: &mut Map<String, Value>) {
    let Some(old_type) = o.get("type").and_then(Value::as_str) else {
        if o.contains_key("rules") && o.contains_key("fallback") {
            o.insert("type".to_owned(), json!("rule_based"));
        }
        return;
    };
    let old_type = old_type.strip_prefix("minecraft:").unwrap_or(old_type).to_owned();
    let new_type = match old_type.as_str() {
        "simple_state_provider" => "simple",
        "weighted_state_provider" => "weighted",
        "randomized_int_state_provider" => "randomized_int",
        "rotated_block_provider" => "rotated",
        "noise_provider" => "noise",
        "dual_noise_provider" => "dual_noise",
        "noise_threshold_provider" => "noise_threshold",
        "rule_based_state_provider" => "rule_based",
        "flower" | "no_bonemeal_flower" => "random_patch",
        "glow_lichen" => "multiface_growth",
        "pointed_dripstone" => "speleothem",
        "dripstone_cluster" => "speleothem_cluster",
        "ice_spike" => "spike",
        "forest_rock" => "block_blob",
        same => same,
    };
    if new_type != old_type {
        o.insert("type".to_owned(), json!(new_type));
    }
    let mut fill = |fields: &[(&str, Value)]| {
        for (name, value) in fields {
            o.entry(*name).or_insert_with(|| value.clone());
        }
    };
    let dripstone = [
        ("base_block", json!({"Name": "dripstone_block"})),
        ("pointed_block", json!({"Name": "pointed_dripstone"})),
        ("replaceable_blocks", json!("#dripstone_replaceable_blocks")),
    ];
    match old_type.as_str() {
        "glow_lichen" => fill(&[("block", json!("glow_lichen"))]),
        "pointed_dripstone" => {
            fill(&dripstone);
            rename(o, "chance_of_taller_dripstone", "chance_of_taller_generation");
        }
        "dripstone_cluster" => {
            fill(&dripstone);
            for (old, new) in [
                (
                    "chance_of_dripstone_column_at_max_distance_from_center",
                    "chance_of_speleothem_at_max_distance_from_center",
                ),
                (
                    "dripstone_block_layer_thickness",
                    "speleothem_block_layer_thickness",
                ),
                (
                    "max_distance_from_edge_affecting_chance_of_dripstone_column",
                    "max_distance_from_edge_affecting_chance_of_speleothem",
                ),
            ] {
                rename(o, old, new);
            }
        }
        "large_dripstone" => fill(&dripstone[2..]),
        "ice_spike" => fill(&[
            ("state", json!({"Name": "packed_ice"})),
            ("can_place_on", blocks(&["snow_block"])),
            (
                "can_replace",
                any_of(&[tag("dirt"), blocks(&["snow_block", "ice"])]),
            ),
        ]),
        "forest_rock" => fill(&[(
            "can_place_on",
            any_of(&[tag("dirt"), tag("base_stone_overworld")]),
        )]),
        "huge_brown_mushroom" | "huge_red_mushroom" => fill(&[(
            "can_place_on",
            any_of(&[tag("dirt"), tag("mushroom_grow_block")]),
        )]),
        "root_system" => fill(&[("level_test_distance", json!(0)), ("max_level_deviation", json!(0))]),
        "huge_fungus" => fill(&[("replaceable_blocks", tag("material_plant"))]),
        "lake" => fill(&[
            ("can_place_feature", json!({"type": "true"})),
            (
                "can_replace_with_air_or_fluid",
                not(tag("features_cannot_replace")),
            ),
            (
                "can_replace_with_barrier",
                not(tag("lava_pool_stone_cannot_replace")),
            ),
        ]),
        "spring_feature" => {
            if let Some(Value::Object(state)) = o.get_mut("state") {
                rename(state, "Name", "id");
                rename(state, "Properties", "properties");
            }
        }
        // `TrunkPlacer.setDirtAt`
        "tree" => {
            let force = o.remove("force_dirt") == Some(json!(true));
            if let Some(dirt) = o.remove("dirt_provider") {
                let provider = if force {
                    dirt
                } else {
                    rule(
                        any_of(&[not(tag("dirt")), blocks(&["grass_block", "mycelium"])]),
                        dirt,
                    )
                };
                o.insert("below_trunk_provider".to_owned(), provider);
            }
        }
        // `AlterGroundDecorator.placeBlockAt`
        "alter_ground" => {
            if let Some(provider) = o.get_mut("provider")
                && provider.is_object()
                && crate::codec::type_name(provider).is_ok_and(|t| t != "rule_based")
            {
                *provider = rule(tag("dirt"), provider.take());
            }
        }
        _ => {}
    }
}
