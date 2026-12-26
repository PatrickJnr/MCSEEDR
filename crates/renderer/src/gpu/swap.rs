pub(super) type Area = [i64; 3];
type Tile = (Area, bool);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Waiting,
    Coming(f32),
    Shown,
    Going(f32),
    Gone,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Show {
    area: Option<Area>,
    stage: Stage,
    pub(super) wanted: bool,
}

fn eased(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

fn touch(a: Area, b: Area) -> bool {
    (0..2).all(|axis| a[axis] < b[axis] + b[2] && b[axis] < a[axis] + a[2])
}

fn at(tiles: &[Tile], area: Area) -> impl Iterator<Item = &Tile> {
    tiles.iter().filter(move |(other, _)| touch(*other, area))
}

fn further(stage: Stage, wanted: bool, passed: f32) -> Stage {
    match stage {
        Stage::Coming(part) if part + passed >= 1.0 => Stage::Shown,
        Stage::Coming(part) => Stage::Coming(part + passed),
        Stage::Going(part) if part + passed < 1.0 => Stage::Going(part + passed),
        Stage::Going(_) if wanted => Stage::Waiting,
        Stage::Going(_) => Stage::Gone,
        rest => rest,
    }
}

impl Show {
    pub(super) fn new(area: Option<Area>) -> Self {
        Self {
            area,
            stage: Stage::Waiting,
            wanted: true,
        }
    }

    pub(super) fn share(&self) -> [f32; 2] {
        match self.stage {
            Stage::Waiting | Stage::Gone => [0.0; 2],
            Stage::Coming(part) => [0.0, eased(part)],
            Stage::Shown => [0.0, 1.0],
            Stage::Going(part) => [eased(part), 1.0],
        }
    }

    pub(super) fn settled(&self) -> bool {
        self.wanted && self.stage == Stage::Shown
    }

    pub(super) fn gone(&self) -> bool {
        self.stage == Stage::Gone
    }

    fn on_top(&self, passed: f32) -> Stage {
        let part = match self.stage {
            Stage::Coming(part) => part,
            Stage::Shown => 1.0,
            _ => 0.0,
        };
        if self.wanted {
            further(Stage::Coming(part), true, passed)
        } else if part > passed {
            Stage::Coming(part - passed)
        } else {
            Stage::Gone
        }
    }
}

pub(super) fn is_solid([from, to]: [f32; 2]) -> bool {
    to - from >= 0.5
}

pub(super) fn step(shows: &mut [&mut Show], absent: &[Area], passed: f32) -> bool {
    let mut leaving = Vec::new();
    let mut coming: Vec<Tile> = absent.iter().map(|area| (*area, false)).collect();
    for show in shows.iter() {
        let Some(area) = show.area else {
            continue;
        };
        match (show.wanted, show.stage) {
            (false, Stage::Shown) => leaving.push((area, true)),
            (false, Stage::Coming(_) | Stage::Going(_)) => leaving.push((area, false)),
            (true, Stage::Waiting) => coming.push((area, true)),
            (true, Stage::Going(_)) => coming.push((area, false)),
            _ => {}
        }
    }
    let ready = |area: Area, others: &[Tile], own: &[Tile]| {
        at(others, area).all(|(other, ready)| *ready && at(own, *other).all(|(_, ready)| *ready))
    };
    let mut turned = false;
    for show in shows {
        let before = is_solid(show.share());
        show.stage = match (show.area, show.stage, show.wanted) {
            (None, ..) => show.on_top(passed),
            (_, Stage::Waiting, false) => Stage::Gone,
            (Some(area), Stage::Waiting, true) if ready(area, &leaving, &coming) => {
                further(Stage::Coming(0.0), true, passed)
            }
            (Some(area), Stage::Shown, false) if ready(area, &coming, &leaving) => {
                further(Stage::Going(0.0), false, passed)
            }
            (_, stage @ (Stage::Coming(_) | Stage::Going(_)), wanted) => {
                further(stage, wanted, passed)
            }
            (_, stage, _) => stage,
        };
        turned |= before != is_solid(show.share());
    }
    turned
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashMap;

    struct Dice(u64);

    impl Dice {
        fn below(&mut self, limit: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % limit
        }

        fn split(&mut self, [x, z, size]: Area, tiles: &mut Vec<Area>) {
            if size == 1 || self.below(3) == 0 {
                tiles.push([x, z, size]);
                return;
            }
            let half = size / 2;
            for corner in 0..4 {
                let at = [x + corner % 2 * half, z + corner / 2 * half, half];
                self.split(at, tiles);
            }
        }
    }

    #[test]
    fn every_place_is_shown_exactly_once_while_tiles_change() {
        let mut dice = Dice(0x5EED_CAFE_1234_5678);
        let mut live: FxHashMap<Area, Show> = FxHashMap::default();
        let mut covered = [[false; 8]; 8];
        let (mut wanted, mut swaps) = (Vec::new(), 0);
        for frame in 0..60_000 {
            if frame == 0 || dice.below(40) == 0 {
                wanted.clear();
                dice.split([0, 0, 8], &mut wanted);
            }
            live.values_mut().for_each(|show| show.wanted = false);
            let mut absent = Vec::new();
            for area in &wanted {
                if !live.contains_key(area) && dice.below(6) == 0 {
                    live.insert(*area, Show::new(Some(*area)));
                }
                match live.get_mut(area) {
                    Some(show) => show.wanted = true,
                    None => absent.push(*area),
                }
            }
            let passed = [0.03, 0.07, 0.4, 1.0][dice.below(4) as usize];
            step(&mut live.values_mut().collect::<Vec<_>>(), &absent, passed);
            live.retain(|_, show| !show.gone());
            for (x, z) in (0..64).map(|index| (index % 8, index / 8)) {
                let mut shares: Vec<[f32; 2]> = live
                    .iter()
                    .filter(|(area, _)| touch(**area, [x, z, 1]))
                    .map(|(_, show)| show.share())
                    .filter(|[from, to]| to > from)
                    .collect();
                shares.sort_by(|a, b| a[0].total_cmp(&b[0]));
                swaps += usize::from(shares.len() == 2);
                let end = shares
                    .iter()
                    .try_fold(0.0, |at, [from, to]| (*from == at).then_some(*to));
                let end = end.unwrap_or_else(|| panic!("frame {frame} at {x} {z}: {shares:?}"));
                let covered = &mut covered[z as usize][x as usize];
                assert!(!*covered || end == 1.0, "frame {frame}: {shares:?}");
                *covered |= end == 1.0;
            }
        }
        assert!(swaps > 100_000, "{swaps}");
    }

    #[test]
    fn a_chunk_above_the_far_land_turns_back_without_a_jump() {
        let mut show = Show::new(None);
        let mut last = 0.0;
        for frame in 0..40 {
            show.wanted = frame < 6 || (12..30).contains(&frame);
            step(&mut [&mut show], &[], 0.1);
            let [from, to] = show.share();
            assert!(
                from == 0.0 && (to - last).abs() < 0.16,
                "{frame}: {last} {to}"
            );
            last = to;
        }
        assert!(show.gone());
    }
}
