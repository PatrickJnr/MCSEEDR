use super::*;
use crate::camera::{EYE_HEIGHT, Feel};
use mcseedr_core::{Particle, Spray};
use mcseedr_java::{BlockEntry, Moment, Particles, Surroundings};

const PICTURE_TICKS: usize = 400;
const BIOME_LEAVES: u8 = 3;
const FOLIAGE: u8 = 2;

pub(super) struct Air {
    particles: Particles,
    posed_at: Option<[f64; 3]>,
}

struct Around<'a> {
    streamer: &'a Streamer,
    colors: &'a EnvironmentColors,
    top: i32,
    rains: bool,
}

impl Air {
    pub(super) fn of(version: &str, seed: Seed, textures: Option<&BlockTextures>) -> Option<Self> {
        Some(Self {
            particles: Particles::new(McVersion::parse(version)?, seed, textures),
            posed_at: None,
        })
    }

    pub(super) fn pose_again(&mut self) {
        self.posed_at = None;
    }
}

impl Surroundings for Around<'_> {
    fn block(&self, [x, y, z]: [i32; 3]) -> Option<&BlockEntry> {
        let (chunk, x, z) = self.streamer.inside(x, z).filter(|_| y <= self.top)?;
        chunk.block_at(x, y, z)
    }

    fn light(&self, at: [i32; 3]) -> [u8; 2] {
        self.streamer.light(at)
    }

    fn tint(&self, [x, y, z]: [i32; 3], entry: &BlockEntry) -> [u8; 3] {
        if entry.tint_kind != BIOME_LEAVES {
            return entry.fixed_tint;
        }
        let spots = (-2..=2).flat_map(|east| (-2..=2).map(move |south| (x + east, z + south)));
        let tints = spots.filter_map(|(x, z)| {
            let (chunk, x, z) = self.streamer.inside(x, z)?;
            chunk.biome_tint(x, y, z, FOLIAGE)
        });
        let (mut sum, mut count) = ([0; 3], 0);
        for tint in tints {
            count += 1;
            (0..3).for_each(|channel| sum[channel] += u32::from(tint[channel]));
        }
        sum.map(|channel| (channel / count.max(1)) as u8)
    }

    fn drifting(&self, [x, y, z]: [i32; 3]) -> Option<(&str, f32)> {
        self.colors
            .ambient_particle(&self.streamer.biome_at(x, y, z)?.name)
    }

    fn rain_top(&self, x: i32, z: i32) -> Option<i32> {
        let top = self.streamer.rain_top(x, z).filter(|_| self.rains)?;
        let biome = &self.streamer.biome_at(x, top, z)?.name;
        let rains = self.colors.biome_precipitates(biome);
        (rains && !self.colors.biome_snows(biome, x, top, z)).then_some(top)
    }

    fn sources(&self, found: &mut dyn FnMut([i32; 3], Spray, u8)) {
        for (at, kind, way) in self.streamer.sprays() {
            found(at, kind, way);
        }
    }
}

impl McseedrApp {
    fn around(&self) -> Around<'_> {
        Around {
            streamer: &self.streamer,
            colors: &self.environment,
            top: self.applied_cut.unwrap_or(i32::MAX),
            rains: self.rain > 0.0,
        }
    }

    fn moment(&self) -> Moment {
        let center = if self.rig.mode().at_eye() {
            self.rig.camera().eye
        } else {
            self.rig.now().at
        };
        Moment {
            center,
            rain: self.rain,
            darkness: self
                .environment
                .sky_darkness(self.prefs.time_of_day, self.rain),
            nether: self.dimension == Dimension::Nether,
            foam: self.prefs.visual_effects,
        }
    }

    pub(super) fn kick_up(&mut self) {
        let Some(mut air) = self.air.take_if(|_| self.prefs.particles) else {
            return;
        };
        let (moment, world) = (self.moment(), self.around());
        let pose = self.rig.goal();
        let [x, y, z] = pose.at;
        for feel in &self.rig.feels {
            let below = |lift: f64| [[x, y - EYE_HEIGHT + lift, z]; 2];
            let (at, might) = match feel {
                Feel::Land(fallen) => (below(0.0), (fallen - 1.0) / 8.0),
                Feel::Splash(speed) => (below(0.3), speed / 14.0),
                Feel::Crash(lost) => {
                    let look = pose.ahead();
                    let front = |far: f64| [x + look[0] * far, y - 0.3, z + look[2] * far];
                    ([front(0.1), front(1.0)], lost / 16.0)
                }
                _ => continue,
            };
            air.particles
                .burst(at, might.clamp(0.0, 1.5), &moment, &world);
        }
        self.air = Some(air);
    }

    pub(super) fn advance_particles(&mut self, dt: f64) {
        let Some(mut air) = self.air.take_if(|_| self.prefs.particles) else {
            return;
        };
        let moment = self.moment();
        let center = moment.center;
        let world = self.around();
        if self.scene_clock.is_none() {
            air.particles.advance(dt, &moment, &world);
        } else if self.stream_status.settled() && air.posed_at != Some(center) {
            air.particles.clear();
            (0..PICTURE_TICKS).for_each(|_| air.particles.tick(&moment, &world));
            air.posed_at = Some(center);
        }
        self.air = Some(air);
    }

    pub(super) fn shown_particles(&self) -> Vec<Particle> {
        let air = self.air.as_ref().filter(|_| self.prefs.particles);
        air.map_or_else(Vec::new, |air| air.particles.shown(&self.around()))
    }
}
