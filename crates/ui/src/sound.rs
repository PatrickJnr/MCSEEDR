use rodio::buffer::SamplesBuffer;
use rodio::mixer::Mixer;
use rodio::source::{ChannelVolume, Source};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};
use std::f32::consts::TAU;
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;
const TAKES: usize = 5;
const REOPEN: Duration = Duration::from_secs(5);
const SCALE: [f32; 10] = [
    146.83, 174.61, 196.0, 220.0, 261.63, 293.66, 349.23, 392.0, 440.0, 523.25,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Grass,
    Earth,
    Sand,
    Gravel,
    Stone,
    Wood,
    Snow,
    Leaves,
    Metal,
    Cloth,
}

impl Ground {
    pub const ALL: [Self; 10] = [
        Self::Grass,
        Self::Earth,
        Self::Sand,
        Self::Gravel,
        Self::Stone,
        Self::Wood,
        Self::Snow,
        Self::Leaves,
        Self::Metal,
        Self::Cloth,
    ];

    pub fn of(block: &str) -> Self {
        let name = block.trim_start_matches("minecraft:");
        let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
        if has(&["snow"]) {
            Self::Snow
        } else if has(&["sandstone"]) {
            Self::Stone
        } else if has(&["sand", "concrete_powder"]) {
            Self::Sand
        } else if has(&["gravel", "suspicious"]) {
            Self::Gravel
        } else if has(&["leaves", "azalea", "vine", "bush"]) {
            Self::Leaves
        } else if has(&["wool", "carpet", "_bed"]) {
            Self::Cloth
        } else if has(&[
            "grass", "moss", "fern", "flower", "mycelium", "nylium", "hay",
        ]) {
            Self::Grass
        } else if has(&["dirt", "podzol", "mud", "clay", "farmland", "path", "soul"]) {
            Self::Earth
        } else if has(&["iron", "gold_block", "copper", "chain", "anvil"]) {
            Self::Metal
        } else if has(&[
            "log", "plank", "wood", "oak", "spruce", "birch", "jungle", "acacia", "mangrove",
            "cherry", "bamboo", "barrel", "chest", "stem", "hyphae", "crimson", "warped",
        ]) {
            Self::Wood
        } else {
            Self::Stone
        }
    }

    fn voice(self) -> Voice {
        let voice = |seconds, low, high, grains, thump, ring| Voice {
            seconds,
            low,
            high,
            grains,
            thump,
            ring,
        };
        match self {
            Self::Grass => voice(0.17, 700.0, 4200.0, 9, 0.25, 0.0),
            Self::Earth => voice(0.14, 180.0, 1500.0, 5, 0.6, 0.0),
            Self::Sand => voice(0.2, 1200.0, 5200.0, 16, 0.15, 0.0),
            Self::Gravel => voice(0.2, 900.0, 6000.0, 7, 0.35, 0.0),
            Self::Stone => voice(0.09, 500.0, 3200.0, 2, 0.5, 0.0),
            Self::Wood => voice(0.13, 150.0, 1300.0, 2, 0.7, 190.0),
            Self::Snow => voice(0.24, 500.0, 2600.0, 20, 0.2, 0.0),
            Self::Leaves => voice(0.22, 1800.0, 7500.0, 12, 0.05, 0.0),
            Self::Metal => voice(0.22, 700.0, 5000.0, 2, 0.4, 610.0),
            Self::Cloth => voice(0.12, 90.0, 700.0, 4, 0.6, 0.0),
        }
    }
}

struct Voice {
    seconds: f32,
    low: f32,
    high: f32,
    grains: usize,
    thump: f32,
    ring: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Splash,
    Stroke,
    Spread,
    Launch,
    Crash,
    Hurt,
    Chime,
    Finish,
    Bird,
    Cricket,
    Drip,
    Click,
}

const CUES: [Cue; 12] = [
    Cue::Splash,
    Cue::Stroke,
    Cue::Spread,
    Cue::Launch,
    Cue::Crash,
    Cue::Hurt,
    Cue::Chime,
    Cue::Finish,
    Cue::Bird,
    Cue::Cricket,
    Cue::Drip,
    Cue::Click,
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scene {
    pub wind: f32,
    pub rain: f32,
    pub water: f32,
    pub under: f32,
    pub deep: f32,
}

impl Scene {
    fn parts(self) -> [f32; 5] {
        [self.wind, self.rain, self.water, self.under, self.deep]
    }
}

struct Dice(u32);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }

    fn noise(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }

    fn within(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }
}

#[derive(Default)]
struct Band {
    low: f32,
    body: f32,
}

impl Band {
    fn pass(&mut self, value: f32, floor: f32, roof: f32) -> f32 {
        let share = |pitch: f32| 1.0 - (-TAU * pitch / RATE as f32).exp();
        self.body += (value - self.body) * share(roof);
        self.low += (self.body - self.low) * share(floor);
        self.body - self.low
    }
}

type Clip = Arc<[f32]>;

fn length(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}

fn shape(seconds: f32, mut wave: impl FnMut(f32) -> f32) -> Vec<f32> {
    let count = length(seconds);
    let edge = length(0.004) as f32;
    (0..count)
        .map(|index| {
            let ends = (index as f32 / edge).min((count - index) as f32 / edge);
            wave(index as f32 / RATE as f32) * ends.min(1.0)
        })
        .collect()
}

fn levelled(mut clip: Vec<f32>, peak: f32) -> Clip {
    let loudest = clip
        .iter()
        .fold(1e-6_f32, |most, value| most.max(value.abs()));
    clip.iter_mut().for_each(|value| *value *= peak / loudest);
    clip.into()
}

fn footstep(voice: &Voice, dice: &mut Dice) -> Clip {
    let grains: Vec<(f32, f32, f32)> = (0..voice.grains)
        .map(|index| {
            let start = if index == 0 {
                0.0
            } else {
                dice.within(0.0, voice.seconds * 0.6)
            };
            (start, dice.within(0.3, 1.0), dice.within(60.0, 220.0))
        })
        .collect();
    let pitch = dice.within(0.9, 1.1);
    let mut band = Band::default();
    let clip = shape(voice.seconds, |t| {
        let crumbs: f32 = grains
            .iter()
            .filter(|(start, ..)| t >= *start)
            .map(|(start, loud, decay)| loud * (-(t - start) * decay).exp())
            .sum();
        let rough = band.pass(dice.noise(), voice.low, voice.high * pitch) * crumbs * 2.0;
        let thump = (TAU * 78.0 * pitch * t).sin() * (-t * 38.0).exp() * voice.thump;
        let ring = (TAU * voice.ring * pitch * t).sin() + (TAU * voice.ring * 2.71 * t).sin() * 0.4;
        rough + thump + ring * (-t * 34.0).exp() * 0.3
    });
    levelled(clip, 0.6)
}

fn bell(t: f32, pitch: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    [(1.0, 1.0), (2.0, 0.35), (3.01, 0.16), (5.4, 0.06)]
        .into_iter()
        .map(|(part, loud)| {
            (TAU * pitch * part * t).sin() * loud * (-t * decay * part.sqrt()).exp()
        })
        .sum::<f32>()
        * (t * 250.0).min(1.0)
}

fn melody(seconds: f32, notes: &[(f32, f32)]) -> Vec<f32> {
    shape(seconds, |t| {
        notes
            .iter()
            .map(|(start, pitch)| bell(t - start, *pitch, 2.4))
            .sum()
    })
}

fn cue(kind: Cue, dice: &mut Dice) -> Clip {
    let mut band = Band::default();
    let turn = dice.within(0.9, 1.12);
    match kind {
        Cue::Splash => levelled(
            shape(0.8, |t| {
                let roof = 4800.0 * (-t * 4.0).exp() + 500.0;
                band.pass(dice.noise(), 250.0, roof) * (t * 60.0).min(1.0) * (-t * 6.0).exp()
            }),
            0.7,
        ),
        Cue::Stroke => levelled(
            shape(0.6, |t| {
                let swell = (t / 0.6 * TAU * 0.5).sin().powi(2);
                band.pass(dice.noise(), 200.0, 1100.0 * turn) * swell
            }),
            0.4,
        ),
        Cue::Spread => levelled(
            shape(0.45, |t| {
                let flap = (t * 45.0).min(1.0) * (-t * 11.0).exp();
                band.pass(dice.noise(), 120.0, 1700.0) * flap * (1.0 + (TAU * 21.0 * t).sin())
            }),
            0.7,
        ),
        Cue::Launch => levelled(
            shape(1.6, |t| {
                let roar = (t * 14.0).min(1.0) * (-t * 2.3).exp();
                band.pass(dice.noise(), 160.0, 900.0 + 2600.0 * roar) * roar
            }),
            0.8,
        ),
        Cue::Crash => levelled(
            shape(0.5, |t| {
                let body = (TAU * (95.0 - 60.0 * t) * t).sin() * (-t * 11.0).exp();
                body + band.pass(dice.noise(), 200.0, 2400.0) * (-t * 26.0).exp() * 1.6
            }),
            0.9,
        ),
        Cue::Hurt => levelled(
            shape(0.32, |t| {
                let body = (TAU * (150.0 - 170.0 * t) * turn * t).sin() * (-t * 13.0).exp();
                body + band.pass(dice.noise(), 100.0, 800.0) * (-t * 30.0).exp()
            }),
            0.7,
        ),
        Cue::Chime => levelled(
            melody(
                3.2,
                &[(0.0, 293.66), (0.16, 440.0), (0.32, 587.33), (0.6, 880.0)],
            ),
            0.6,
        ),
        Cue::Finish => levelled(
            melody(
                5.5,
                &[
                    (0.0, 146.83),
                    (0.0, 293.66),
                    (0.3, 349.23),
                    (0.6, 440.0),
                    (0.9, 523.25),
                    (1.4, 587.33),
                    (1.4, 220.0),
                    (2.1, 880.0),
                ],
            ),
            0.65,
        ),
        Cue::Bird => {
            let calls: Vec<(f32, f32, f32)> = (0..3 + (dice.next() * 3.0) as usize)
                .map(|index| {
                    let start = index as f32 * dice.within(0.13, 0.17);
                    (
                        start,
                        dice.within(2500.0, 3900.0),
                        dice.within(-9000.0, 9000.0),
                    )
                })
                .collect();
            levelled(
                shape(1.0, |t| {
                    calls
                        .iter()
                        .map(|(start, pitch, sweep)| {
                            let into = t - start;
                            if !(0.0..0.09).contains(&into) {
                                return 0.0;
                            }
                            let swell = (into / 0.09 * TAU * 0.5).sin().powi(2);
                            (TAU * (pitch + sweep * into) * into).sin() * swell
                        })
                        .sum()
                }),
                0.3,
            )
        }
        Cue::Cricket => levelled(
            shape(0.7, |t| {
                let pulse = (TAU * 27.0 * t).sin().max(0.0).powi(2);
                let swell = (t / 0.7 * TAU * 0.5).sin();
                (TAU * 4300.0 * turn * t).sin() * pulse * swell
            }),
            0.2,
        ),
        Cue::Drip => levelled(
            shape(0.4, |t| {
                (TAU * (900.0 * turn + 1500.0 * t) * t).sin() * (-t * 20.0).exp()
            }),
            0.4,
        ),
        Cue::Click => levelled(
            shape(0.05, |t| (TAU * 1250.0 * t).sin() * (-t * 110.0).exp()),
            0.35,
        ),
    }
}

fn circled(mut clip: Vec<f32>, seconds: f32) -> Vec<f32> {
    let keep = length(seconds);
    let over = clip.len() - keep;
    for index in 0..over {
        let part = index as f32 / over as f32;
        clip[index] = clip[index] * part.sqrt() + clip[keep + index] * (1.0 - part).sqrt();
    }
    clip.truncate(keep);
    clip
}

fn bed(part: usize, dice: &mut Dice) -> Clip {
    let seconds = [13.0, 9.0, 11.0, 12.0, 17.0][part];
    let mut band = Band::default();
    let mut slow = 0.0_f32;
    let mut drop = 0.0_f32;
    let clip = shape(seconds + 1.0, |t| {
        slow += (dice.noise() * 60.0 - slow) * 0.00004;
        let noise = dice.noise();
        match part {
            0 => {
                let gust = 0.5 + 0.28 * (TAU * t / 6.5).sin() + 0.2 * (TAU * t / 4.33).sin();
                band.pass(noise, 90.0, 260.0 + 520.0 * gust) * (0.4 + gust)
            }
            1 => {
                if dice.next() < 0.004 {
                    drop = dice.within(0.4, 1.6);
                }
                drop *= 0.985;
                band.pass(noise, 900.0, 7000.0) * (0.55 + drop)
            }
            2 => {
                let lap = 0.6 + 0.25 * (TAU * t / 2.75).sin() + 0.15 * (TAU * t / 1.1).sin();
                band.pass(noise, 260.0, 700.0 + 900.0 * lap) * lap
            }
            3 => band.pass(noise, 30.0, 210.0) * (1.0 + 0.4 * (TAU * t / 6.0).sin()),
            _ => {
                let hum = (TAU * 55.0 * t).sin() + (TAU * 82.4 * t).sin() * 0.6;
                let swell = 0.6 + 0.4 * (TAU * t / 8.5).sin();
                hum * 0.03 * swell + band.pass(noise, 40.0, 240.0) + slow * 0.001
            }
        }
    });
    levelled(circled(clip, seconds), 0.5)
}

struct Bank {
    steps: Vec<[Clip; TAKES]>,
    cues: Vec<[Clip; TAKES]>,
    beds: [Clip; 5],
    notes: Vec<Clip>,
}

impl Bank {
    fn make() -> Self {
        let mut dice = Dice(0x6d2b_79f5);
        Self {
            steps: Ground::ALL
                .iter()
                .map(|ground| std::array::from_fn(|_| footstep(&ground.voice(), &mut dice)))
                .collect(),
            cues: CUES
                .iter()
                .map(|kind| std::array::from_fn(|_| cue(*kind, &mut dice)))
                .collect(),
            beds: std::array::from_fn(|part| bed(part, &mut dice)),
            notes: SCALE
                .iter()
                .map(|pitch| levelled(shape(6.0, |t| bell(t, *pitch, 0.9)), 0.35))
                .collect(),
        }
    }
}

fn source(clip: &Clip) -> SamplesBuffer {
    let one = NonZero::<u16>::MIN;
    let rate = NonZero::new(RATE).unwrap_or(NonZero::<u32>::MIN);
    SamplesBuffer::new(one, rate, clip.to_vec())
}

fn play(mixer: &Mixer, clip: &Clip, volume: f32, pitch: f32, pan: f32) {
    let sides = [1.0 - pan.max(0.0) * 0.8, 1.0 + pan.min(0.0) * 0.8];
    let loud = sides.map(|side| side * volume);
    mixer.add(ChannelVolume::new(source(clip).speed(pitch), loud.to_vec()));
}

struct Output {
    sink: MixerDeviceSink,
    beds: [Player; 5],
    lost: Arc<AtomicBool>,
}

impl Output {
    fn open(bank: &Bank) -> Option<Self> {
        let lost = Arc::new(AtomicBool::new(false));
        let seen = lost.clone();
        let mut sink = DeviceSinkBuilder::from_default_device()
            .ok()?
            .with_error_callback(move |_| seen.store(true, Ordering::Relaxed))
            .open_stream()
            .ok()?;
        sink.log_on_drop(false);
        let beds = std::array::from_fn(|part| {
            let player = Player::connect_new(sink.mixer());
            player.set_volume(0.0);
            player.append(source(&bank.beds[part]).repeat_infinite());
            player
        });
        Some(Self { sink, beds, lost })
    }
}

pub struct Sounds {
    bank: Option<Bank>,
    making: Option<mpsc::Receiver<Bank>>,
    output: Option<Output>,
    tried: Option<Instant>,
    levels: [f32; 5],
    dice: Dice,
    next_note: f32,
    note: usize,
    pub volume: f32,
    pub music: f32,
}

impl Default for Sounds {
    fn default() -> Self {
        Self {
            bank: None,
            making: None,
            output: None,
            tried: None,
            levels: [0.0; 5],
            dice: Dice(0x9e37_79b9),
            next_note: 6.0,
            note: 4,
            volume: 0.0,
            music: 0.0,
        }
    }
}

impl Sounds {
    fn ready(&mut self) -> bool {
        if self.volume <= 0.0 {
            self.output = None;
            self.tried = None;
            return false;
        }
        if self.bank.is_none() {
            let making = self.making.get_or_insert_with(|| {
                let (send, receive) = mpsc::channel();
                thread::spawn(move || {
                    let _ = send.send(Bank::make());
                });
                receive
            });
            let Ok(bank) = making.try_recv() else {
                return false;
            };
            self.bank = Some(bank);
            self.making = None;
        }
        let gone = |output: &Output| output.lost.load(Ordering::Relaxed);
        if self.output.as_ref().is_some_and(gone) {
            self.output = None;
        }
        if self.output.is_none() && self.tried.is_none_or(|at| at.elapsed() > REOPEN) {
            self.tried = Some(Instant::now());
            self.output = self.bank.as_ref().and_then(Output::open);
        }
        self.output.is_some()
    }

    pub fn advance(&mut self, scene: Scene, dt: f32) {
        if !self.ready() {
            return;
        }
        let share = 1.0 - (-dt * 2.5).exp();
        for (level, wanted) in self.levels.iter_mut().zip(scene.parts()) {
            *level += (wanted.clamp(0.0, 1.0) - *level) * share;
        }
        if let Some(output) = &self.output {
            for (player, level) in output.beds.iter().zip(self.levels) {
                player.set_volume(level * self.volume);
            }
        }
        self.next_note -= dt;
        if self.music > 0.0 && self.next_note <= 0.0 {
            self.play_note();
        }
    }

    fn play_note(&mut self) {
        let step = (self.dice.next() * 5.0) as i32 - 2;
        let last = SCALE.len() as i32 - 1;
        self.note = (self.note as i32 + step).clamp(0, last) as usize;
        let rests = self.dice.next() < 0.18;
        self.next_note = if rests {
            self.dice.within(9.0, 22.0)
        } else {
            [0.6, 1.2, 1.2, 2.4][(self.dice.next() * 3.99) as usize]
        };
        let pan = self.dice.within(-0.5, 0.5);
        let loud = self.music * self.volume * self.dice.within(0.5, 1.0);
        if let (Some(bank), Some(output)) = (&self.bank, &self.output) {
            play(output.sink.mixer(), &bank.notes[self.note], loud, 1.0, pan);
        }
    }

    fn one(&mut self, pick: impl Fn(&Bank) -> &[Clip; TAKES], volume: f32, pitch: f32, pan: f32) {
        let take = (self.dice.next() * (TAKES as f32 - 0.01)) as usize;
        let pitch = pitch * self.dice.within(0.94, 1.06);
        let loud = volume * self.volume;
        if let (Some(bank), Some(output)) = (&self.bank, &self.output) {
            play(output.sink.mixer(), &pick(bank)[take], loud, pitch, pan);
        }
    }

    pub fn step(&mut self, ground: Ground, volume: f32, pitch: f32) {
        self.one(|bank| &bank.steps[ground as usize], volume, pitch, 0.0);
    }

    pub fn now_and_then(&mut self, kind: Cue, chance: f32) {
        if self.dice.next() < chance {
            let volume = self.dice.within(0.15, 0.6);
            let pan = self.dice.noise();
            self.cue(kind, volume, pan);
        }
    }

    pub fn cue(&mut self, kind: Cue, volume: f32, pan: f32) {
        self.one(|bank| &bank.cues[kind as usize], volume, 1.0, pan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clip_is_audible_finite_and_ends_quietly() {
        let bank = Bank::make();
        let shots = bank.steps.iter().chain(&bank.cues).flatten();
        for clip in shots.chain(&bank.notes) {
            let peak = clip
                .iter()
                .fold(0.0_f32, |most, value| most.max(value.abs()));
            assert!(clip.iter().all(|value| value.is_finite()));
            assert!((0.1..=0.95).contains(&peak), "{peak}");
            assert!(clip[0].abs() < 0.01 && clip[clip.len() - 1].abs() < 0.02);
        }
    }

    #[test]
    fn beds_repeat_without_a_click() {
        let bank = Bank::make();
        for clip in &bank.beds {
            let jumps = clip.windows(2).map(|pair| (pair[1] - pair[0]).abs());
            let largest = jumps.fold(0.0_f32, f32::max);
            let seam = (clip[0] - clip[clip.len() - 1]).abs();
            assert!(seam <= largest, "{seam} {largest}");
        }
    }

    #[test]
    fn a_sound_on_the_right_is_louder_on_the_right() {
        let two = NonZero::new(2_u16).unwrap();
        let (mixer, output) = rodio::mixer::mixer(two, NonZero::new(RATE).unwrap());
        let clip: Clip = vec![0.5; 4000].into();
        play(&mixer, &clip, 1.0, 1.0, 1.0);
        let heard: Vec<f32> = output.take(4000).collect();
        let side = |from: usize| {
            heard
                .iter()
                .skip(from)
                .step_by(2)
                .map(|v| v.abs())
                .sum::<f32>()
        };
        assert!(side(1) > side(0) * 3.0);
    }

    #[test]
    fn blocks_choose_the_ground_they_look_like() {
        let cases = [
            ("minecraft:grass_block", Ground::Grass),
            ("minecraft:sandstone", Ground::Stone),
            ("minecraft:red_sand", Ground::Sand),
            ("minecraft:snow_block", Ground::Snow),
            ("minecraft:oak_leaves", Ground::Leaves),
            ("minecraft:spruce_planks", Ground::Wood),
            ("minecraft:deepslate", Ground::Stone),
            ("minecraft:white_carpet", Ground::Cloth),
        ];
        for (block, ground) in cases {
            assert_eq!(Ground::of(block), ground, "{block}");
        }
    }
}
