#![allow(semicolon_in_expressions_from_non_local_macros)] // nih-plug's VST3 macro
//! Tôle: a plate reverb. Dense from the first instant, bright, with no room in it; the decay of
//! the lows, of the middle and of the highs is set in seconds and drawn.

mod editor;
pub mod i18n;
pub mod plate;
pub mod presets;

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use plate::{Plate, Settings};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Set by the standalone program when asked to play something into the plate.
pub static DEMO: AtomicBool = AtomicBool::new(false);

/// What the audio thread tells the interface: the highest sample in, of the plate and out since
/// the interface last looked (it puts zero back), and what the ducking takes off, in decibels.
pub struct Meters {
    pub input_peak: AtomicF32,
    pub plate_peak: AtomicF32,
    pub output_peak: AtomicF32,
    pub duck_db: AtomicF32,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            input_peak: AtomicF32::new(0.0),
            plate_peak: AtomicF32::new(0.0),
            output_peak: AtomicF32::new(0.0),
            duck_db: AtomicF32::new(0.0),
        }
    }
}

#[derive(Params)]
pub struct ToleParams {
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,
    /// Interface language (`fr`, `en`); empty until the user chooses, in which case the system
    /// language is followed.
    #[persist = "language"]
    language: Arc<parking_lot::RwLock<String>>,

    #[id = "predelay"]
    pub predelay: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "low"]
    pub low: FloatParam,
    #[id = "high"]
    pub high: FloatParam,
    #[id = "lowcut"]
    pub low_cut: FloatParam,
    #[id = "highcut"]
    pub high_cut: FloatParam,
    #[id = "modulation"]
    pub modulation: FloatParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "duck"]
    pub duck: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
}

/// A share shown in percent.
fn percent(name: &str, default: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max })
        .with_unit(" %")
        .with_value_to_string(Arc::new(|value| format!("{:.0}", (value * 100.0).round() + 0.0)))
        .with_string_to_value(Arc::new(|text| {
            let number: f32 = text.trim().trim_end_matches('%').trim().parse().ok()?;
            Some(number / 100.0)
        }))
}

/// A frequency on a scale where every octave has the same room.
fn hertz(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(Arc::new(|value| {
        if value >= 1_000.0 {
            format!("{:.1} kHz", value / 1_000.0)
        } else {
            format!("{value:.0} Hz")
        }
    }))
    .with_string_to_value(Arc::new(|text| {
        let text = text.trim().to_lowercase();
        let (number, scale) = match text.strip_suffix("khz").or_else(|| text.strip_suffix('k')) {
            Some(number) => (number, 1_000.0),
            None => (text.trim_end_matches("hz"), 1.0),
        };
        Some(number.trim().parse::<f32>().ok()? * scale)
    }))
}

/// How long a band lasts against the middle.
fn times(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_step_size(0.05)
        .with_value_to_string(Arc::new(|value| format!("× {value:.2}")))
        .with_string_to_value(Arc::new(|text| {
            text.trim().trim_start_matches(['×', 'x']).trim().parse().ok()
        }))
}

impl Default for ToleParams {
    fn default() -> Self {
        let defaults = Settings::default();
        Self {
            editor_state: EguiState::from_size(editor::WIDTH, editor::HEIGHT),
            language: Arc::default(),
            predelay: FloatParam::new(
                "Pre-delay",
                defaults.predelay_ms as f32,
                FloatRange::Skewed {
                    min: 0.0,
                    max: plate::MAX_PREDELAY_MS as f32,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_step_size(1.0)
            .with_unit(" ms")
            .with_value_to_string(Arc::new(|value| format!("{value:.0}"))),
            decay: FloatParam::new(
                "Decay",
                defaults.decay_s as f32,
                FloatRange::Skewed {
                    min: 0.3,
                    max: 8.0,
                    factor: FloatRange::skew_factor(-1.2),
                },
            )
            .with_step_size(0.05)
            .with_unit(" s")
            .with_value_to_string(Arc::new(|value| format!("{value:.2}"))),
            low: times("Low decay", defaults.low as f32, 0.5, 2.0),
            high: times("High decay", defaults.high as f32, 0.1, 1.0),
            low_cut: hertz("Low cut", defaults.low_cut_hz as f32, 20.0, 1_000.0),
            high_cut: hertz("High cut", defaults.high_cut_hz as f32, 1_000.0, 20_000.0),
            modulation: percent("Movement", defaults.modulation as f32, 1.0),
            width: percent("Width", defaults.width as f32, 1.5),
            duck: FloatParam::new("Ducking", 0.0, FloatRange::Linear { min: 0.0, max: 18.0 })
                .with_step_size(0.5)
                .with_unit(" dB")
                .with_value_to_string(Arc::new(|value| format!("{:.1}", (value * 2.0).round() / 2.0 + 0.0))),
            mix: percent("Mix", defaults.mix as f32, 1.0),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
        }
    }
}

impl ToleParams {
    /// The controls as the plate wants them.
    pub(crate) fn settings(&self) -> Settings {
        Settings {
            predelay_ms: self.predelay.value() as f64,
            decay_s: self.decay.value() as f64,
            low: self.low.value() as f64,
            high: self.high.value() as f64,
            low_cut_hz: self.low_cut.value() as f64,
            high_cut_hz: self.high_cut.value() as f64,
            modulation: self.modulation.value() as f64,
            width: self.width.value() as f64,
            duck_db: self.duck.value() as f64,
            mix: self.mix.value() as f64,
            bypass: self.bypass.value(),
        }
    }
}

/// A snare, then a plucked note, with silence after each: something for the plate to answer when
/// there is no host.
struct DemoSource {
    time: f64,
    noise: u32,
}

impl DemoSource {
    fn next(&mut self, sample_rate: f64) -> f32 {
        const EVERY: f64 = 1.6;
        self.time += 1.0 / sample_rate;
        let turn = (self.time / EVERY) as u64;
        let since = self.time - turn as f64 * EVERY;
        self.noise = self.noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let hiss = (self.noise >> 8) as f64 / 8_388_608.0 - 1.0;
        let sound = if turn % 2 == 0 {
            (-since * 30.0).exp() * (0.5 * hiss + 0.4 * (std::f64::consts::TAU * 190.0 * since).sin())
        } else {
            let note = [220.0, 277.18, 329.63, 246.94][((turn / 2) % 4) as usize];
            0.6 * (-since * 5.0).exp()
                * ((std::f64::consts::TAU * note * since).sin()
                    + 0.35 * (std::f64::consts::TAU * 2.0 * note * since).sin())
                / 1.35
        };
        sound as f32
    }
}

pub struct Tole {
    params: Arc<ToleParams>,
    meters: Arc<Meters>,
    plate: Plate,
    demo: DemoSource,
    sample_rate: f64,
}

impl Default for Tole {
    fn default() -> Self {
        Self {
            params: Arc::new(ToleParams::default()),
            meters: Arc::new(Meters::default()),
            plate: Plate::new(48_000.0),
            demo: DemoSource { time: 0.0, noise: 1 },
            sample_rate: 48_000.0,
        }
    }
}

impl Plugin for Tole {
    const NAME: &'static str = "Tole";
    const VENDOR: &'static str = "r3dlight";
    const URL: &'static str = "https://github.com/r3dlight/tole";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.meters.clone())
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate as f64;
        self.plate = Plate::new(self.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.plate.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let settings = self.params.settings();
        let channels = buffer.as_slice();
        if DEMO.load(Ordering::Relaxed) {
            for index in 0..channels.first().map_or(0, |channel| channel.len()) {
                let sample = self.demo.next(self.sample_rate);
                for channel in channels.iter_mut() {
                    channel[index] = sample;
                }
            }
        }

        let (mut input, mut plate, mut output, mut duck) = (0f32, 0f32, 0f32, 0f32);
        self.plate.process(&settings, channels, |frame| {
            input = input.max(frame.dry[0].abs()).max(frame.dry[1].abs());
            plate = plate.max(frame.wet[0].abs()).max(frame.wet[1].abs());
            output = output.max(frame.out[0].abs()).max(frame.out[1].abs());
            duck = duck.min(frame.duck_db);
        });
        // The interface takes the peaks and puts zero back, so that nothing is missed between
        // two of its frames.
        let meters = &self.meters;
        for (meter, peak) in [
            (&meters.input_peak, input),
            (&meters.plate_peak, plate),
            (&meters.output_peak, output),
        ] {
            if peak > meter.load(Ordering::Relaxed) {
                meter.store(peak, Ordering::Relaxed);
            }
        }
        meters.duck_db.store(duck, Ordering::Relaxed);

        // The plate goes on after the sound has stopped.
        let tail = settings.longest() * 1.5 + settings.predelay_ms * 0.001 + 0.5;
        ProcessStatus::Tail((self.sample_rate * tail) as u32)
    }
}

impl ClapPlugin for Tole {
    const CLAP_ID: &'static str = "org.r3dlight.tole";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Plate reverb: dense from the first instant, bright, with the decay of each band in seconds");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Reverb,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Tole {
    const VST3_CLASS_ID: [u8; 16] = *b"TolePlateReverb!";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

// Left out when the crate is used as a library by a program that holds several plugins: each
// would otherwise define the same entry points.
#[cfg(feature = "export")]
nih_export_clap!(Tole);
#[cfg(feature = "export")]
nih_export_vst3!(Tole);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_controls_start_where_the_plate_does() {
        let (mine, its) = (ToleParams::default().settings(), Settings::default());
        for (a, b) in [
            (mine.predelay_ms, its.predelay_ms),
            (mine.decay_s, its.decay_s),
            (mine.low, its.low),
            (mine.high, its.high),
            (mine.low_cut_hz, its.low_cut_hz),
            (mine.high_cut_hz, its.high_cut_hz),
            (mine.modulation, its.modulation),
            (mine.width, its.width),
            (mine.duck_db, its.duck_db),
            (mine.mix, its.mix),
        ] {
            assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} {b}");
        }
        assert_eq!(mine.bypass, its.bypass);
    }

    #[test]
    fn every_preset_is_within_the_controls() {
        let params = ToleParams::default();
        for preset in presets::PRESETS {
            let s = preset.settings;
            for (param, value) in [
                (&params.predelay, s.predelay_ms),
                (&params.decay, s.decay_s),
                (&params.low, s.low),
                (&params.high, s.high),
                (&params.low_cut, s.low_cut_hz),
                (&params.high_cut, s.high_cut_hz),
                (&params.modulation, s.modulation),
                (&params.width, s.width),
                (&params.duck, s.duck_db),
                (&params.mix, s.mix),
            ] {
                let back = param.preview_plain(param.preview_normalized(value as f32));
                assert!(
                    (back - value as f32).abs() <= 1e-3 * (value as f32).abs().max(1.0),
                    "{}: {value} → {back}",
                    param.name()
                );
            }
        }
    }

    #[test]
    fn the_demo_stays_within_full_scale() {
        let mut demo = DemoSource { time: 0.0, noise: 1 };
        let peak = (0..480_000).fold(0f32, |peak, _| peak.max(demo.next(48_000.0).abs()));
        assert!(peak > 0.4 && peak < 1.0, "{peak}");
    }
}
