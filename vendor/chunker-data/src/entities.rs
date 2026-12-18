//! Code-defined entity and item data that worldgen needs for `Mob.finalizeSpawn`: default attribute
//! values per entity type (`DefaultAttributes`) and the `enchantable` value of items.

use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, bail};
use rustc_hash::FxHashMap;

use crate::McVersion;

pub struct EntityTables {
    /// Entity type -> (attribute -> default base value).
    attributes: FxHashMap<String, FxHashMap<String, f64>>,
    /// Item -> `DataComponents.ENCHANTABLE` value.
    enchantable: FxHashMap<String, i32>,
}

static TABLES_1_18_2: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_19: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_19_3: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_19_4: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_20_1: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_20_4: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_20_6: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_1: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_3: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_4: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_5: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_6: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_7: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_8: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_9: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_10: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_1_21_11: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_26_1: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_26_2: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_26_3: OnceLock<Arc<EntityTables>> = OnceLock::new();
static TABLES_26_4: OnceLock<Arc<EntityTables>> = OnceLock::new();

impl EntityTables {
    /// The embedded tables for a version.
    pub fn for_version(version: McVersion) -> Arc<EntityTables> {
        match version {
            McVersion::V1_18_2 => TABLES_1_18_2
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.18.2/entity_attributes.txt"),
                            include_str!("../data/1.18.2/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_19 => TABLES_1_19
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.19/entity_attributes.txt"),
                            include_str!("../data/1.19/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_19_3 => TABLES_1_19_3
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.19.3/entity_attributes.txt"),
                            include_str!("../data/1.19.3/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_19_4 => TABLES_1_19_4
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.19.4/entity_attributes.txt"),
                            include_str!("../data/1.19.4/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_20_1 => TABLES_1_20_1
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.20.1/entity_attributes.txt"),
                            include_str!("../data/1.20.1/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_20_4 => TABLES_1_20_4
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.20.4/entity_attributes.txt"),
                            include_str!("../data/1.20.4/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_20_6 => TABLES_1_20_6
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.20.6/entity_attributes.txt"),
                            include_str!("../data/1.20.6/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_1 => TABLES_1_21_1
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.1/entity_attributes.txt"),
                            include_str!("../data/1.21.1/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_3 => TABLES_1_21_3
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.3/entity_attributes.txt"),
                            include_str!("../data/1.21.3/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_4 => TABLES_1_21_4
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.4/entity_attributes.txt"),
                            include_str!("../data/1.21.4/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_5 => TABLES_1_21_5
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.5/entity_attributes.txt"),
                            include_str!("../data/1.21.5/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_6 => TABLES_1_21_6
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.6/entity_attributes.txt"),
                            include_str!("../data/1.21.6/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_7 => TABLES_1_21_7
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.7/entity_attributes.txt"),
                            include_str!("../data/1.21.7/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_8 => TABLES_1_21_8
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.8/entity_attributes.txt"),
                            include_str!("../data/1.21.8/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_9 => TABLES_1_21_9
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.9/entity_attributes.txt"),
                            include_str!("../data/1.21.9/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_10 => TABLES_1_21_10
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.10/entity_attributes.txt"),
                            include_str!("../data/1.21.10/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V1_21_11 => TABLES_1_21_11
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/1.21.11/entity_attributes.txt"),
                            include_str!("../data/1.21.11/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V26_1 => TABLES_26_1
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/26.1/entity_attributes.txt"),
                            include_str!("../data/26.1/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V26_2 => TABLES_26_2
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/26.2/entity_attributes.txt"),
                            include_str!("../data/26.2/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V26_3 => TABLES_26_3
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/26.3/entity_attributes.txt"),
                            include_str!("../data/26.3/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
            McVersion::V26_4 => TABLES_26_4
                .get_or_init(|| {
                    Arc::new(
                        Self::parse(
                            include_str!("../data/26.4/entity_attributes.txt"),
                            include_str!("../data/26.4/item_enchantable.txt"),
                        )
                        .expect("embedded entity tables"),
                    )
                })
                .clone(),
        }
    }

    fn parse(attributes_text: &str, enchantable_text: &str) -> Result<Self> {
        let mut attributes = FxHashMap::default();
        for line in attributes_text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let (entity, list) = line.split_once('|').with_context(|| format!("bad line {line}"))?;
            let mut map = FxHashMap::default();
            for entry in list.split(',').filter(|e| !e.is_empty()) {
                let (attribute, bits) = entry
                    .split_once('=')
                    .with_context(|| format!("bad entry {entry}"))?;
                let bits = u64::from_str_radix(bits, 16).with_context(|| format!("bad value {entry}"))?;
                map.insert(attribute.to_owned(), f64::from_bits(bits));
            }
            attributes.insert(entity.to_owned(), map);
        }
        let mut enchantable = FxHashMap::default();
        for line in enchantable_text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let Some((item, value)) = line.split_once('=') else {
                bail!("bad line {line}");
            };
            enchantable.insert(item.to_owned(), value.parse()?);
        }
        Ok(Self {
            attributes,
            enchantable,
        })
    }

    /// `DefaultAttributes.getSupplier(type).getBaseValue(attribute)`; `None` if the type lacks it.
    pub fn attribute_base(&self, entity: &str, attribute: &str) -> Option<f64> {
        self.attributes.get(entity)?.get(attribute).copied()
    }

    /// The default `enchantable` component of an item, `None` for items that can't be enchanted.
    pub fn enchantable(&self, item: &str) -> Option<i32> {
        self.enchantable.get(item).copied()
    }
}
