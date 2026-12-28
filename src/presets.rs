//! Places to start from, by what the plate is put on. The figures are choices, to be changed by
//! ear; the mix is left where it is, since it depends on whether the plate sits on the track or
//! on a send.

use crate::plate::Settings;

pub struct Preset {
    pub settings: Settings,
}

pub const COUNT: usize = 6;

#[allow(clippy::too_many_arguments)]
const fn preset(
    predelay_ms: f64,
    decay_s: f64,
    low: f64,
    high: f64,
    low_cut_hz: f64,
    high_cut_hz: f64,
    modulation: f64,
    duck_db: f64,
) -> Preset {
    Preset {
        settings: Settings {
            predelay_ms,
            decay_s,
            low,
            high,
            low_cut_hz,
            high_cut_hz,
            modulation,
            width: 1.0,
            duck_db,
            mix: 0.25,
            bypass: false,
        },
    }
}

/// In the order of [`crate::i18n`]: vocal, short and close; vocal, long, for a ballad; snare;
/// guitar; piano and keys; a short dark plate that thickens without being heard as a reverb.
pub const PRESETS: [Preset; COUNT] = [
    preset(40.0, 1.3, 1.0, 0.55, 200.0, 8_000.0, 0.3, 3.0),
    preset(70.0, 2.8, 1.1, 0.45, 220.0, 7_000.0, 0.4, 6.0),
    preset(10.0, 1.1, 0.8, 0.7, 250.0, 10_000.0, 0.2, 0.0),
    preset(25.0, 1.8, 1.0, 0.5, 180.0, 7_500.0, 0.35, 0.0),
    preset(20.0, 2.2, 1.2, 0.4, 150.0, 6_500.0, 0.3, 0.0),
    preset(0.0, 0.6, 1.0, 0.35, 250.0, 5_000.0, 0.15, 0.0),
];

impl Preset {
    /// Whether the controls are where the preset puts them, the mix, the width and the bypass
    /// aside.
    pub fn matches(&self, settings: &Settings) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).max(1.0);
        let mine = &self.settings;
        near(mine.predelay_ms, settings.predelay_ms)
            && near(mine.decay_s, settings.decay_s)
            && near(mine.low, settings.low)
            && near(mine.high, settings.high)
            && near(mine.low_cut_hz, settings.low_cut_hz)
            && near(mine.high_cut_hz, settings.high_cut_hz)
            && near(mine.modulation, settings.modulation)
            && near(mine.duck_db, settings.duck_db)
    }
}
