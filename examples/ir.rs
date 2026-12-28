//! What the plate answers to a click, in figures: how dense its echoes are over time, and how
//! even the spectrum of its tail is. `ir <decay> <modulation>`.
use tole::plate::{Plate, Settings};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let decay: f64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1.8);
    let modulation: f64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(0.3);
    let settings = Settings {
        mix: 1.0,
        predelay_ms: 0.0,
        decay_s: decay,
        modulation,
        low_cut_hz: 20.0,
        high_cut_hz: 20_000.0,
        ..Settings::default()
    };
    let rate = 48_000.0;
    let frames = (rate * (decay * 2.0 + 2.5)) as usize;
    let (mut left, mut right) = (vec![0f32; frames], vec![0f32; frames]);
    left[0] = 1.0;
    right[0] = 1.0;
    let mut plate = Plate::new(rate);
    for (l, r) in left.chunks_mut(512).zip(right.chunks_mut(512)) {
        plate.process(&settings, &mut [l, r], |_| {});
    }
    // `ir <decay> <modulation> noise`: the same figures for noise that dies away as fast, which is
    // what a tail with no ringing at all gives.
    if args.get(3).is_some() {
        let mut seed = 7u64;
        for (n, sample) in left.iter_mut().enumerate() {
            let mut sum = 0.0;
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                sum += (seed >> 11) as f64 / (1u64 << 53) as f64;
            }
            *sample = ((sum - 6.0) * 0.03 * 10f64.powf(-3.0 * n as f64 / rate / decay)) as f32;
        }
    }
    // Share of the samples beyond one standard deviation in 20 ms, against what noise gives
    // (Abel and Huang): 1 is as dense as noise.
    print!("density");
    for at in [0.005, 0.01, 0.02, 0.04, 0.08, 0.15, 0.3] {
        let centre = (at * rate) as usize;
        let piece = &left[centre.saturating_sub(480)..centre + 480];
        let mean = piece.iter().map(|s| *s as f64).sum::<f64>() / piece.len() as f64;
        let deviation = (piece.iter().map(|s| (*s as f64 - mean).powi(2)).sum::<f64>() / piece.len() as f64).sqrt();
        let beyond = piece.iter().filter(|s| (**s as f64 - mean).abs() > deviation).count() as f64;
        print!("  {:.0} ms: {:.2}", at * 1000.0, beyond / piece.len() as f64 / 0.3173);
    }
    println!();
    // The spectrum of one second of the tail, every 0.5 Hz from 200 Hz to 4 kHz: a diffuse tail
    // spreads by about 5.6 dB around its mean; a ringing one has peaks far above.
    let from = (0.25 * rate) as usize;
    let tail: Vec<f64> = left[from..from + 2 * rate as usize]
        .iter()
        .enumerate()
        .map(|(n, s)| *s as f64 * (0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / (2.0 * rate)).cos()))
        .collect();
    let mut levels = Vec::new();
    let mut hertz = 200.0;
    while hertz < 4_000.0 {
        let step = std::f64::consts::TAU * hertz / rate;
        let (mut re, mut im) = (0.0, 0.0);
        for (n, sample) in tail.iter().enumerate().step_by(2) {
            re += sample * (step * n as f64).cos();
            im += sample * (step * n as f64).sin();
        }
        levels.push(10.0 * (re * re + im * im).max(1e-30).log10());
        hertz += 0.5;
    }
    let mut worst: f64 = 0.0;
    let mut spread = 0.0;
    for piece in levels.chunks(400) {
        let mean = piece.iter().sum::<f64>() / piece.len() as f64;
        spread += piece.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / piece.len() as f64;
        let mut sorted = piece.to_vec();
        sorted.sort_by(f64::total_cmp);
        worst = worst.max(sorted[sorted.len() - 1] - sorted[sorted.len() / 2]);
        let over = sorted[sorted.len() - 1] - sorted[sorted.len() / 2];
        print!(" {over:.0}");
    }
    let spread = (spread / (levels.len() / 400) as f64).sqrt();
    let peak = left.iter().fold(0f32, |m, s| m.max(s.abs()));
    println!("spectrum of the tail: spread {spread:.1} dB, highest peak {worst:.1} dB over the median; peak of the answer {peak:.3}");
}
