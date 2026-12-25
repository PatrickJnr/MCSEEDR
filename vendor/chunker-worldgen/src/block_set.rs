//! Bit sets over block states, used for block tags and block predicates on hot paths.

use anyhow::Result;
use chunker_data::{Identifier, McVersion};
use chunker_data::blocks::{BlockRegistry, BlockState};

use crate::registry::WorldgenRegistries;

/// Set of block states (all states of a block are members when the block is).
#[derive(Clone, Debug, Default)]
pub struct StateSet {
    bits: Vec<u64>,
}

impl StateSet {
    pub fn empty(reg: &BlockRegistry) -> Self {
        Self {
            bits: vec![0; reg.state_count().div_ceil(64)],
        }
    }

    #[inline(always)]
    pub fn contains(&self, state: BlockState) -> bool {
        let i = state.0 as usize;
        self.bits.get(i >> 6).is_some_and(|w| w & (1 << (i & 63)) != 0)
    }

    pub fn is_empty(&self) -> bool {
        self.bits.iter().all(|w| *w == 0)
    }

    pub fn insert_block(&mut self, reg: &BlockRegistry, block: &Identifier) {
        let Some(b) = reg.block_by_name(block) else { return };
        let info = reg.block(b);
        for s in info.first_state..info.first_state + info.state_count {
            self.bits[(s as usize) >> 6] |= 1 << (s as usize & 63);
        }
    }

    pub fn insert_all(&mut self, other: &StateSet) {
        for (w, o) in self.bits.iter_mut().zip(&other.bits) {
            *w |= o;
        }
    }

    pub fn insert_where(&mut self, reg: &BlockRegistry, member: impl Fn(BlockState) -> bool) {
        (0..reg.state_count())
            .map(|i| BlockState(i as u16))
            .filter(|s| member(*s))
            .for_each(|s| self.insert_state(s));
    }

    pub fn insert_state(&mut self, state: BlockState) {
        let i = state.0 as usize;
        if let Some(w) = self.bits.get_mut(i >> 6) {
            *w |= 1 << (i & 63);
        }
    }
}

impl WorldgenRegistries {
    /// Resolves `#ns:tag` of `tags/block` into a state set (cached).
    pub fn block_tag(&self, tag: &Identifier) -> Result<std::sync::Arc<StateSet>> {
        if let Some(s) = self.block_tags.lock().get(tag) {
            return Ok(s.clone());
        }
        let blocks = &self.blocks;
        let mut set = StateSet::empty(blocks);
        if tag.path() == "replaceable_by_mushrooms" && self.version() < McVersion::V1_21_5 {
            // `!state.isSolidRender(level, pos)`
            set.insert_where(blocks, |s| !blocks.flags(s).is_solid_render());
        } else if let Some(members) = crate::old_tags::block(self.version(), tag.path()) {
            for m in members {
                match m.strip_prefix('#') {
                    Some(inner) => set.insert_all(&*self.block_tag(&Identifier::vanilla(inner))?),
                    None => set.insert_block(blocks, &Identifier::vanilla(m)),
                }
            }
        } else {
            let members = self
                .packs
                .resolve_tag("block", tag, &|id| blocks.block_by_name(id).is_some())?;
            for m in &members {
                set.insert_block(blocks, m);
            }
        }
        let set = std::sync::Arc::new(set);
        self.block_tags.lock().insert(tag.clone(), set.clone());
        Ok(set)
    }
}
