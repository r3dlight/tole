//! The plate: what goes in is delayed, filtered, smeared the way a sheet of steel smears a
//! knock (the highs run ahead of the lows), made dense by a few all-pass filters, then goes
//! round sixteen delay lines that feed one another without loss. Each line takes off, at every
//! turn, what its length owes to the decay asked for in the lows, the middle and the highs: the
//! decay times are in seconds and are the ones heard.
//!
//! A plate has no first echoes and no room: it is dense at once, bright, and its lows last
//! longer than its highs. It is driven at one point and picked up at two.

use std::f64::consts::PI;

/// Delay lines the sound goes round.
const LINES: usize = 16;
/// Their lengths, in milliseconds: none a multiple of another, short enough for the echoes to be
/// come back soon, long enough in all (about 1.3 s) for the tail to have no pitch: the plate then has
/// more than one resonance per hertz, as a sheet of steel of two square metres has.
const LENGTHS_MS: [f64; LINES] = [
    31.0, 37.0, 41.0, 47.0, 53.0, 59.0, 67.0, 73.0, 79.0, 89.0, 97.0, 103.0, 109.0, 127.0, 137.0, 149.0,
];
/// All-pass filters that make the knock dense before it goes round: milliseconds and gain.
const DIFFUSERS: [(f64, f64); 4] = [(4.31, 0.7), (6.07, 0.7), (9.53, 0.6), (13.19, 0.6)];
/// First-order all-pass filters that let the highs run ahead of the lows, as bending waves do in
/// steel: how many at 48 kHz, and their coefficient. About 6 ms between the lows and the highs.
const DISPERSION: (usize, f32) = (64, 0.65);
/// Under and above these the decay is that of the lows and of the highs.
pub const LOW_HZ: f64 = 300.0;
pub const HIGH_HZ: f64 = 4_500.0;
/// The longest the sound waits before the plate.
pub const MAX_PREDELAY_MS: f64 = 250.0;
/// How far the lines that move are moved, at most, in milliseconds, and how fast, in hertz.
const WOBBLE_MS: f64 = 0.35;
const WOBBLE_HZ: [f64; 8] = [0.31, 0.47, 0.73, 1.03, 0.39, 0.59, 0.87, 1.21];
/// The lines that move: one in two.
const WOBBLING: [usize; 8] = [0, 2, 4, 6, 9, 11, 13, 15];
/// Time the gains take to follow their controls, in seconds.
const GLIDE_SECONDS: f64 = 0.03;
/// The level the sound that ducks the plate is read over: it comes down fast and back slowly.
const DUCK_TIMES: (f64, f64) = (0.005, 0.25);
/// The plate is ducked in full by a sound above the first of these, not at all under the second.
const DUCK_DB: (f64, f64) = (-18.0, -48.0);
/// How loud the pickups hear the knock before it has gone round, against what comes back.
const EARLY: f32 = 0.5;
/// The decay the level of the plate is set for, see [`Plate::level`].
const USUAL_DECAY: f64 = 1.8;
/// Brings the plate, at the usual decay, to the level of what goes in: a steady sound comes out
/// as loud wet as dry. Measured, see the tests.
const LEVEL: f64 = 0.873;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Time before the plate starts, in milliseconds.
    pub predelay_ms: f64,
    /// Time the middle of the spectrum takes to fall by 60 dB, in seconds.
    pub decay_s: f64,
    /// Decay of the lows and of the highs against that of the middle: 1 for the same.
    pub low: f64,
    pub high: f64,
    /// What goes to the plate is cut under and above these, in hertz.
    pub low_cut_hz: f64,
    pub high_cut_hz: f64,
    /// How much the plate moves, from 0 to 1: it keeps a long tail from ringing.
    pub modulation: f64,
    /// Width of the plate: 0 for one point, 1 as picked up, more for wider.
    pub width: f64,
    /// How far the plate comes down while the sound plays, in decibels.
    pub duck_db: f64,
    /// Share of the plate in what comes out: 1 for the plate alone.
    pub mix: f64,
    pub bypass: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            predelay_ms: 20.0,
            decay_s: USUAL_DECAY,
            low: 1.2,
            high: 0.5,
            low_cut_hz: 150.0,
            high_cut_hz: 9_000.0,
            modulation: 0.3,
            width: 1.0,
            duck_db: 0.0,
            mix: 0.25,
            bypass: false,
        }
    }
}

impl Settings {
    /// Seconds a band takes to fall by 60 dB: 0 for the lows, 1 for the middle, 2 for the highs.
    pub fn decay_of(&self, band: usize) -> f64 {
        let decay = self.decay_s.max(0.05);
        match band {
            0 => decay * self.low.max(0.05),
            1 => decay,
            _ => decay * self.high.max(0.05),
        }
    }

    /// The longest of the three, for the tail the host is told to wait for.
    pub fn longest(&self) -> f64 {
        (0..3).map(|band| self.decay_of(band)).fold(0.0, f64::max)
    }
}

/// What happened over one sample, for the meters.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub dry: [f32; 2],
    pub wet: [f32; 2],
    pub out: [f32; 2],
    /// What the ducking takes off the plate, in decibels, zero or less.
    pub duck_db: f32,
}

/// Numbers too small to be heard are zero: left alone they slow the processor down.
#[inline]
fn settle(value: f32) -> f32 {
    if value.abs() < 1e-18 {
        0.0
    } else {
        value
    }
}

/// A delay line read a whole number of samples back, or between two of them.
#[derive(Clone, Debug)]
struct Line {
    samples: Vec<f32>,
    at: usize,
}

impl Line {
    fn new(length: usize) -> Self {
        Self {
            samples: vec![0.0; length.max(4)],
            at: 0,
        }
    }

    fn clear(&mut self) {
        self.samples.fill(0.0);
    }

    #[inline]
    fn write(&mut self, value: f32) {
        self.samples[self.at] = value;
        self.at += 1;
        if self.at == self.samples.len() {
            self.at = 0;
        }
    }

    /// The sample written `back` writes ago: 1 for the last one.
    #[inline]
    fn read(&self, back: usize) -> f32 {
        let length = self.samples.len();
        self.samples[(self.at + length - back) % length]
    }

    /// The same between two samples, on a curve through the four around.
    #[inline]
    fn read_between(&self, back: f64) -> f32 {
        let whole = back.floor();
        let t = (back - whole) as f32;
        let whole = whole as usize;
        let (a, b, c, d) = (
            self.read(whole.saturating_sub(1).max(1)),
            self.read(whole),
            self.read(whole + 1),
            self.read(whole + 2),
        );
        // Catmull-Rom, from `b` (t = 0) to `c` (t = 1).
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    }
}

/// A Schroeder all-pass filter: every frequency goes through as loud, each at its own time.
#[derive(Clone, Debug)]
struct Diffuser {
    line: Line,
    length: usize,
    gain: f32,
}

impl Diffuser {
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.line.read(self.length);
        let fed = settle(input + self.gain * delayed);
        self.line.write(fed);
        delayed - self.gain * fed
    }
}

/// A filter of the first order: `y = b0 x + b1 x1 − a1 y1`.
#[derive(Clone, Copy, Debug, Default)]
struct First {
    b0: f32,
    b1: f32,
    a1: f32,
    x1: f32,
    y1: f32,
}

impl First {
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let output = settle(self.b0 * input + self.b1 * self.x1 - self.a1 * self.y1);
        self.x1 = input;
        self.y1 = output;
        output
    }

    fn set(&mut self, (b0, b1, a1): (f64, f64, f64)) {
        self.b0 = b0 as f32;
        self.b1 = b1 as f32;
        self.a1 = a1 as f32;
    }

    fn clear(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// A shelf that leaves the lows alone and gives `gain` to the highs, half of it (in decibels) at
/// `hertz`.
fn high_shelf(gain: f64, hertz: f64, rate: f64) -> (f64, f64, f64) {
    let a = gain.sqrt() * (PI * (hertz / rate).min(0.49)).tan();
    ((gain + a) / (1.0 + a), (a - gain) / (1.0 + a), (a - 1.0) / (1.0 + a))
}

/// A shelf that leaves the highs alone and gives `gain` to the lows, half of it at `hertz`.
fn low_shelf(gain: f64, hertz: f64, rate: f64) -> (f64, f64, f64) {
    let k = (PI * (hertz / rate).min(0.49)).tan();
    let root = gain.sqrt();
    let under = 1.0 + k / root;
    (
        (1.0 + root * k) / under,
        (root * k - 1.0) / under,
        (k / root - 1.0) / under,
    )
}

/// What cuts under `hertz`, then what cuts above it: 6 dB an octave each, twice over.
fn high_pass(hertz: f64, rate: f64) -> (f64, f64, f64) {
    let k = (PI * (hertz / rate).min(0.49)).tan();
    (1.0 / (1.0 + k), -1.0 / (1.0 + k), (k - 1.0) / (1.0 + k))
}

fn low_pass(hertz: f64, rate: f64) -> (f64, f64, f64) {
    let k = (PI * (hertz / rate).min(0.49)).tan();
    (k / (1.0 + k), k / (1.0 + k), (k - 1.0) / (1.0 + k))
}

fn is_prime(n: usize) -> bool {
    n >= 2 && (2..).take_while(|d| d * d <= n).all(|d| !n.is_multiple_of(d))
}

/// The sixteen sums and differences of sixteen numbers that keep their energy: each line then
/// feeds all the others as much, half of them upside down.
#[inline]
fn mingle(values: &mut [f32; LINES]) {
    let mut span = 1;
    while span < LINES {
        let mut start = 0;
        while start < LINES {
            for n in start..start + span {
                let (a, b) = (values[n], values[n + span]);
                values[n] = a + b;
                values[n + span] = a - b;
            }
            start += 2 * span;
        }
        span *= 2;
    }
    for value in values.iter_mut() {
        *value *= 0.25;
    }
}

/// How the plate is driven and picked up: the signs each line takes the sound with, and gives it
/// to the left and to the right with. The two pickups share no pattern, so they hear two tails.
const DRIVE: [f32; LINES] = [
    1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0, -1.0,
];
const LEFT: [f32; LINES] = [
    1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0, -1.0,
];
const RIGHT: [f32; LINES] = [
    1.0, -1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0, -1.0,
];

pub struct Plate {
    rate: f64,
    settings: Option<Settings>,
    predelay: Line,
    /// Where the pre-delay is read, in samples: it glides to where it is asked.
    waited: f64,
    cuts: [First; 4],
    dispersion: Vec<First>,
    diffusers: Vec<Diffuser>,
    lines: Vec<Line>,
    lengths: [usize; LINES],
    /// What each line takes off at every turn: its gain, then its two shelves.
    gains: [f32; LINES],
    shelves: [[First; 2]; LINES],
    /// Where the moving lines are in their swing, from 0 to 1.
    swing: [f64; 8],
    /// The gains as they are now, on their way to what is asked: the plate, the dry sound, the
    /// width, the level.
    wet: f32,
    dry: f32,
    width: f32,
    level: f32,
    /// Level of what goes in, for the ducking, and what it takes off, in decibels.
    heard: f64,
    duck_db: f64,
}

impl Plate {
    pub fn new(rate: f64) -> Self {
        let samples = |ms: f64| (ms * 0.001 * rate).round() as usize;
        let mut lengths = [0; LINES];
        for (length, ms) in lengths.iter_mut().zip(LENGTHS_MS) {
            // Lengths that share no divisor never fall into step.
            *length = (samples(ms)..).find(|n| is_prime(*n)).unwrap_or(2);
        }
        let room = samples(WOBBLE_MS) + 8;
        let stages = (DISPERSION.0 as f64 * rate / 48_000.0).round() as usize;
        let stage = First {
            b0: -DISPERSION.1,
            b1: 1.0,
            a1: -DISPERSION.1,
            ..First::default()
        };
        Self {
            rate,
            settings: None,
            predelay: Line::new(samples(MAX_PREDELAY_MS) + 8),
            waited: 1.0,
            cuts: [First::default(); 4],
            dispersion: vec![stage; stages],
            diffusers: DIFFUSERS
                .iter()
                .map(|&(ms, gain)| {
                    let length = (samples(ms)..).find(|n| is_prime(*n)).unwrap_or(2);
                    Diffuser {
                        line: Line::new(length + 4),
                        length,
                        gain: gain as f32,
                    }
                })
                .collect(),
            lines: lengths.iter().map(|length| Line::new(length + room)).collect(),
            lengths,
            gains: [0.0; LINES],
            shelves: [[First::default(); 2]; LINES],
            swing: [0.0, 0.25, 0.5, 0.75, 0.125, 0.375, 0.625, 0.875],
            wet: 0.0,
            dry: 1.0,
            width: 1.0,
            level: 0.0,
            heard: 0.0,
            duck_db: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.predelay.clear();
        for filter in self.cuts.iter_mut().chain(self.dispersion.iter_mut()) {
            filter.clear();
        }
        for diffuser in &mut self.diffusers {
            diffuser.line.clear();
        }
        for line in &mut self.lines {
            line.clear();
        }
        for shelf in self.shelves.iter_mut().flatten() {
            shelf.clear();
        }
        self.heard = 0.0;
        self.duck_db = 0.0;
        // The gains start where they are asked, not on their way there.
        self.settings = None;
    }

    /// What the plate is multiplied by for a decay: a long tail holds more sound than a short
    /// one, and is brought down by half of that (in decibels), so that turning the decay changes
    /// the length more than the loudness.
    fn level(&self, settings: &Settings) -> f64 {
        let held = |decay: f64| {
            let power: f64 = self
                .lengths
                .iter()
                .map(|&length| 10f64.powf(-6.0 * length as f64 / self.rate / decay))
                .sum::<f64>()
                / LINES as f64;
            1.0 / (1.0 - power).max(1e-6)
        };
        LEVEL * (held(USUAL_DECAY) / held(settings.decay_of(1))).powf(0.25)
    }

    /// Sets what each line takes off at every turn, and the cuts before the plate.
    fn set(&mut self, settings: &Settings) {
        let rate = self.rate;
        for ((gain, shelves), &length) in self.gains.iter_mut().zip(self.shelves.iter_mut()).zip(&self.lengths) {
            // Sixty decibels over the decay, shared out by the length of the line.
            let seconds = length as f64 / rate;
            let lost = |band: usize| -60.0 * seconds / settings.decay_of(band);
            *gain = 10f64.powf(lost(1) / 20.0) as f32;
            shelves[0].set(low_shelf(10f64.powf((lost(0) - lost(1)) / 20.0), LOW_HZ, rate));
            shelves[1].set(high_shelf(10f64.powf((lost(2) - lost(1)) / 20.0), HIGH_HZ, rate));
        }
        let low_cut = high_pass(settings.low_cut_hz.clamp(10.0, 2_000.0), rate);
        let high_cut = low_pass(settings.high_cut_hz.clamp(500.0, 0.45 * rate), rate);
        self.cuts[0].set(low_cut);
        self.cuts[1].set(low_cut);
        self.cuts[2].set(high_cut);
        self.cuts[3].set(high_cut);
    }

    pub fn process(&mut self, settings: &Settings, channels: &mut [&mut [f32]], mut frame: impl FnMut(Frame)) {
        let first = self.settings.is_none();
        if self.settings.as_ref() != Some(settings) {
            self.set(settings);
            self.settings = Some(*settings);
        }
        let rate = self.rate;
        let mix = if settings.bypass {
            0.0
        } else {
            settings.mix.clamp(0.0, 1.0)
        };
        // Equal power between the dry sound and the plate; all of one at either end.
        let (wet, dry) = ((mix * PI / 2.0).sin() as f32, (mix * PI / 2.0).cos() as f32);
        let width = settings.width.clamp(0.0, 2.0) as f32;
        let level = self.level(settings) as f32;
        let wait = (settings.predelay_ms.clamp(0.0, MAX_PREDELAY_MS) * 0.001 * rate).max(1.0);
        if first {
            (self.wet, self.dry, self.width, self.level, self.waited) = (wet, dry, width, level, wait);
        }
        let glide = (1.0 - (-1.0 / (GLIDE_SECONDS * rate)).exp()) as f32;
        let slide = 1.0 - (-1.0 / (0.15 * rate)).exp();
        let duck_most = settings.duck_db.clamp(0.0, 36.0);
        let (fall, rise) = (
            1.0 - (-1.0 / (DUCK_TIMES.0 * rate)).exp(),
            1.0 - (-1.0 / (DUCK_TIMES.1 * rate)).exp(),
        );
        let wobble = settings.modulation.clamp(0.0, 1.0) * WOBBLE_MS * 0.001 * rate;
        let pair = channels.len() >= 2;
        let count = channels.first().map_or(0, |channel| channel.len());

        for n in 0..count {
            let left = channels[0][n];
            let right = if pair { channels[1][n] } else { left };
            self.wet += (wet - self.wet) * glide;
            self.dry += (dry - self.dry) * glide;
            self.width += (width - self.width) * glide;
            self.level += (level - self.level) * glide;
            self.waited += (wait - self.waited) * slide;

            // One driver: the plate takes the middle of what goes in.
            self.predelay.write(0.5 * (left + right));
            let mut sound = self.predelay.read_between(self.waited);
            for cut in &mut self.cuts {
                sound = cut.process(sound);
            }
            for stage in &mut self.dispersion {
                sound = stage.process(sound);
            }
            // The pickups are on the plate itself: they hear the knock as soon as it has spread,
            // each at its own point, before anything has gone round.
            let mut early = [0.0f32; 2];
            let last = self.diffusers.len() - 1;
            for (index, diffuser) in self.diffusers.iter_mut().enumerate() {
                if index == last {
                    early[1] = sound;
                }
                sound = diffuser.process(sound);
            }
            early[0] = sound;

            // What comes back from the lines, picked up at two points.
            let mut back = [0.0f32; LINES];
            for (index, value) in back.iter_mut().enumerate() {
                *value = self.lines[index].read(self.lengths[index]);
            }
            if wobble > 0.0 {
                for (which, &index) in WOBBLING.iter().enumerate() {
                    let moved = wobble * (1.0 + (2.0 * PI * self.swing[which]).sin());
                    back[index] = self.lines[index].read_between(self.lengths[index] as f64 + moved);
                }
            }
            for (swing, hertz) in self.swing.iter_mut().zip(WOBBLE_HZ) {
                *swing += hertz / rate;
                if *swing >= 1.0 {
                    *swing -= 1.0;
                }
            }
            let (mut picked_left, mut picked_right) = (EARLY * early[0], EARLY * early[1]);
            for index in 0..LINES {
                picked_left += LEFT[index] * back[index];
                picked_right += RIGHT[index] * back[index];
            }

            // Each line loses what its length owes to the decay, then they feed one another.
            for index in 0..LINES {
                let [low, high] = &mut self.shelves[index];
                back[index] = high.process(low.process(back[index] * self.gains[index]));
            }
            mingle(&mut back);
            for index in 0..LINES {
                self.lines[index].write(settle(back[index] + 0.25 * DRIVE[index] * sound));
            }

            // The plate comes down while the sound plays, and back when it stops.
            let level_in = left.abs().max(right.abs()) as f64;
            self.heard += (level_in - self.heard) * if level_in > self.heard { fall } else { rise };
            let duck_db = if duck_most > 0.0 {
                let db = 20.0 * self.heard.max(1e-9).log10();
                let share = ((db - DUCK_DB.1) / (DUCK_DB.0 - DUCK_DB.1)).clamp(0.0, 1.0);
                -duck_most * share * share * (3.0 - 2.0 * share)
            } else {
                0.0
            };
            self.duck_db = duck_db;
            let gain = self.level * 10f64.powf(duck_db / 20.0) as f32;

            let middle = 0.5 * (picked_left + picked_right) * gain;
            let side = 0.5 * (picked_left - picked_right) * gain * self.width;
            let plate = if pair {
                [middle + side, middle - side]
            } else {
                [middle, middle]
            };
            let out = [
                self.dry * left + self.wet * plate[0],
                self.dry * right + self.wet * plate[1],
            ];
            channels[0][n] = out[0];
            if pair {
                channels[1][n] = out[1];
            }
            frame(Frame {
                dry: [left, right],
                wet: plate,
                out,
                duck_db: duck_db as f32,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    /// The plate alone, answering a click: left and right.
    fn answer(settings: &Settings, seconds: f64) -> [Vec<f32>; 2] {
        let mut plate = Plate::new(RATE);
        let frames = (seconds * RATE) as usize;
        let mut channels = [vec![0.0f32; frames], vec![0.0f32; frames]];
        channels[0][0] = 1.0;
        channels[1][0] = 1.0;
        let [left, right] = &mut channels;
        for (left, right) in left.chunks_mut(512).zip(right.chunks_mut(512)) {
            plate.process(settings, &mut [left, right], |_| {});
        }
        channels
    }

    fn alone() -> Settings {
        Settings {
            mix: 1.0,
            predelay_ms: 0.0,
            modulation: 0.0,
            low_cut_hz: 20.0,
            high_cut_hz: 20_000.0,
            ..Settings::default()
        }
    }

    /// One band of a sound: two passes of a filter of the second order around `hertz`.
    fn band(sound: &[f32], hertz: f64) -> Vec<f64> {
        let w = 2.0 * PI * hertz / RATE;
        let alpha = w.sin() / (2.0 * 1.4);
        let (b0, a0, a1, a2) = (alpha, 1.0 + alpha, -2.0 * w.cos(), 1.0 - alpha);
        let mut out: Vec<f64> = sound.iter().map(|&s| s as f64).collect();
        for _ in 0..2 {
            let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
            for sample in out.iter_mut() {
                let x = *sample;
                let y = (b0 * x - b0 * x2 - a1 * y1 - a2 * y2) / a0;
                (x2, x1, y2, y1) = (x1, x, y1, y);
                *sample = y;
            }
        }
        out
    }

    /// Seconds a sound takes to fall by 60 dB, read between −5 and −25 dB of what is left of it.
    fn decay(sound: &[f64]) -> f64 {
        let mut left = 0.0;
        let energy: Vec<f64> = sound
            .iter()
            .rev()
            .map(|sample| {
                left += sample * sample;
                left
            })
            .collect();
        let total = left;
        let at = |db: f64| {
            let wanted = total * 10f64.powf(db / 10.0);
            (energy.len() - energy.partition_point(|&e| e < wanted)) as f64 / RATE
        };
        (at(-25.0) - at(-5.0)) * 3.0
    }

    #[test]
    fn each_band_decays_in_the_time_asked() {
        for (decay_s, low, high) in [(1.8, 1.2, 0.5), (0.8, 1.0, 1.0), (3.5, 1.5, 0.3)] {
            let settings = Settings {
                decay_s,
                low,
                high,
                ..alone()
            };
            let [left, _] = answer(&settings, settings.longest() * 1.6 + 0.5);
            for (band_index, hertz) in [(0, 90.0), (1, 1_000.0), (2, 12_000.0)] {
                let (asked, heard) = (settings.decay_of(band_index), decay(&band(&left, hertz)));
                assert!(
                    (heard / asked - 1.0).abs() < 0.15,
                    "{decay_s} s, {hertz} Hz: asked {asked:.2} s, heard {heard:.2} s"
                );
            }
        }
    }

    #[test]
    fn the_plate_is_dense_at_once_and_dies_away() {
        let [left, right] = answer(&alone(), 6.0);
        // No gap after the knock: every 5 ms of the first 100 holds sound.
        let step = (0.005 * RATE) as usize;
        for (index, piece) in left[step..20 * step].chunks(step).enumerate() {
            let power: f32 = piece.iter().map(|s| s * s).sum::<f32>() / step as f32;
            assert!(power > 1e-7, "silence {} ms after the knock", (index + 1) * 5);
        }
        // And nothing is left three decays later, nor anything that does not end.
        let tail = |sound: &[f32]| sound[sound.len() - 4800..].iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(
            tail(&left) < 1e-4 && tail(&right) < 1e-4,
            "{} {}",
            tail(&left),
            tail(&right)
        );
        assert!(left.iter().chain(&right).all(|s| s.is_finite()));
    }

    #[test]
    fn left_and_right_hear_two_tails_as_loud() {
        let [left, right] = answer(&alone(), 3.0);
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (*a as f64) * (*b as f64)).sum::<f64>();
        let (ll, rr, lr) = (dot(&left, &left), dot(&right, &right), dot(&left, &right));
        assert!((10.0 * (ll / rr).log10()).abs() < 1.0, "{ll} {rr}");
        assert!((lr / (ll * rr).sqrt()).abs() < 0.2, "{}", lr / (ll * rr).sqrt());
        // In one point, both are the same.
        let narrow = Settings { width: 0.0, ..alone() };
        let [left, right] = answer(&narrow, 1.0);
        assert!(left.iter().zip(&right).all(|(l, r)| (l - r).abs() < 1e-6));
    }

    /// A steady hiss through the plate alone: how loud it comes out against how loud it went in,
    /// in decibels.
    fn through(settings: &Settings) -> f64 {
        let mut plate = Plate::new(RATE);
        let mut noise = 1u32;
        let (mut input, mut output) = (0.0f64, 0.0f64);
        let mut block = [[0.0f32; 512]; 2];
        for turn in 0..1_200 {
            for n in 0..512 {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let sample = ((noise >> 8) as f32 / 8_388_608.0 - 1.0) * 0.25;
                block[0][n] = sample;
                block[1][n] = sample;
            }
            let dry: f64 = block[0].iter().map(|s| (*s as f64).powi(2)).sum();
            let [left, right] = &mut block;
            plate.process(settings, &mut [left, right], |_| {});
            // Once the plate is full.
            if turn >= 600 {
                input += dry;
                output += block[0].iter().map(|s| (*s as f64).powi(2)).sum::<f64>();
            }
        }
        10.0 * (output / input).log10()
    }

    #[test]
    fn a_steady_sound_comes_out_of_the_plate_as_loud_as_it_went_in() {
        let usual = through(&alone());
        assert!(usual.abs() < 1.0, "{usual:.2} dB");
        // A longer decay is louder, by less than the sound it holds.
        let long = through(&Settings {
            decay_s: 5.0,
            ..alone()
        });
        assert!(long > usual + 0.5 && long < usual + 3.5, "{long:.2} dB");
    }

    #[test]
    fn nothing_changes_at_zero_and_in_bypass() {
        for settings in [
            Settings {
                mix: 0.0,
                ..Settings::default()
            },
            Settings {
                bypass: true,
                mix: 1.0,
                ..Settings::default()
            },
        ] {
            let mut plate = Plate::new(RATE);
            let mut left: Vec<f32> = (0..4_800).map(|n| (n as f32 * 0.05).sin() * 0.5).collect();
            let before = left.clone();
            let mut right = left.clone();
            plate.process(&settings, &mut [&mut left, &mut right], |_| {});
            assert!(left.iter().zip(&before).all(|(a, b)| (a - b).abs() < 1e-6));
        }
    }

    #[test]
    fn the_plate_waits_for_its_pre_delay() {
        let settings = Settings {
            predelay_ms: 80.0,
            ..alone()
        };
        let [left, _] = answer(&settings, 0.5);
        let before = (0.078 * RATE) as usize;
        assert!(left[..before].iter().all(|s| s.abs() < 1e-5));
        assert!(left[before..before + 2_400].iter().any(|s| s.abs() > 1e-3));
    }

    #[test]
    fn the_plate_comes_down_while_the_sound_plays() {
        let settings = Settings {
            duck_db: 12.0,
            ..alone()
        };
        let mut plate = Plate::new(RATE);
        let mut left = vec![0.5f32; 24_000];
        let mut right = left.clone();
        let mut ducks = Vec::new();
        plate.process(&settings, &mut [&mut left, &mut right], |frame| {
            ducks.push(frame.duck_db)
        });
        assert!((ducks[23_999] + 12.0).abs() < 0.1, "{}", ducks[23_999]);
        // And comes back once it has stopped.
        let mut left = vec![0.0f32; 96_000];
        let mut right = left.clone();
        ducks.clear();
        plate.process(&settings, &mut [&mut left, &mut right], |frame| {
            ducks.push(frame.duck_db)
        });
        assert!(ducks[95_999] > -0.1, "{}", ducks[95_999]);
    }

    #[test]
    fn one_channel_goes_through_too() {
        let mut plate = Plate::new(RATE);
        let mut mono = vec![0.0f32; 48_000];
        mono[0] = 1.0;
        plate.process(&alone(), &mut [&mut mono], |_| {});
        assert!(mono[4_800..].iter().any(|s| s.abs() > 1e-3) && mono.iter().all(|s| s.is_finite()));
    }
}
