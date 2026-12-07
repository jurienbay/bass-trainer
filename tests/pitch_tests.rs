use bass_trainer::pitch::{BassPitchDetector, freq_to_note};
use std::f32::consts::PI;

/// Synthesizes a multi-harmonic bass waveform:
/// pairs of (frequency_hz, amplitude)
fn synth_signal(sample_rate: f32, num_samples: usize, partials: &[(f32, f32)]) -> Vec<f32> {
    (0..num_samples)
        .map(|n| {
            let t = n as f32 / sample_rate;
            partials
                .iter()
                .map(|&(freq, amp)| amp * (2.0 * PI * freq * t).sin())
                .sum()
        })
        .collect()
}

#[test]
fn silence_returns_none_and_zeroed_spectrum() {
    let mut detector = BassPitchDetector::new(48_000.0, 8192);
    let silent = vec![0.0001_f32; 8192];

    let frame = detector.analyze(&silent);
    assert!(frame.pitch.is_none());
    assert!(frame.spectrum.iter().all(|&v| v == 0));
}

#[test]
fn detects_open_bass_strings_accurately() {
    let sample_rate = 48_000.0;
    let fft_size = 8192;
    let mut detector = BassPitchDetector::new(sample_rate, fft_size);

    let open_strings = [
        ("E1", 41.203),
        ("A1", 55.000),
        ("D2", 73.416),
        ("G2", 97.999),
    ];

    for (expected_note, f0) in open_strings {
        // Realistic bass harmonic profile: fundamental + 2nd + 3rd + 4th harmonics
        let signal = synth_signal(
            sample_rate,
            fft_size,
            &[
                (f0, 0.35),
                (f0 * 2.0, 0.45),
                (f0 * 3.0, 0.25),
                (f0 * 4.0, 0.15),
            ],
        );

        let frame = detector.analyze(&signal);
        let pitch = frame
            .pitch
            .unwrap_or_else(|| panic!("Failed to detect {}", expected_note));

        assert_eq!(pitch.note_full, expected_note);
        assert!(
            pitch.cents.abs() < 15.0,
            "{} cents deviation too high: {}",
            expected_note,
            pitch.cents
        );
    }
}

#[test]
fn hps_resists_octave_jump_when_second_harmonic_dominates() {
    let sample_rate = 48_000.0;
    let fft_size = 8192;
    let mut detector = BassPitchDetector::new(sample_rate, fft_size);

    let e1 = 41.203;
    // Weak fundamental (0.15) vs. very strong 2nd harmonic E2 (0.80)
    let signal = synth_signal(
        sample_rate,
        fft_size,
        &[
            (e1, 0.15),
            (e1 * 2.0, 0.80),
            (e1 * 3.0, 0.40),
            (e1 * 4.0, 0.25),
        ],
    );

    let frame = detector.analyze(&signal);
    let pitch = frame
        .pitch
        .expect("Expected pitch detection for weak-fundamental E1");

    // Must lock onto E1 (~41.2 Hz), NOT E2 (~82.4 Hz)
    assert_eq!(pitch.note_full, "E1");
    assert!((pitch.freq - e1).abs() < 1.5);
}

#[test]
fn freq_to_note_calculates_cents_and_octaves() {
    let (note, octave, cents) = freq_to_note(440.0);
    assert_eq!((note, octave), ("A", 4));
    assert!(cents.abs() < 0.01);

    // One semitone above A1 (55 Hz) is A#1 (~58.27 Hz)
    let (note_low, oct_low, cents_low) = freq_to_note(58.2705);
    assert_eq!((note_low, oct_low), ("A#", 1));
    assert!(cents_low.abs() < 0.5);
}

#[test]
fn detects_rapid_hammer_on_transition_in_newest_samples() {
    let sample_rate = 48_000.0;
    let window_size = 8192;
    let mut detector = BassPitchDetector::new(sample_rate, window_size);

    let f2 = 87.307; // Plucked note occupying the older ~115ms
    let g2 = 97.999; // Hammer-on note occupying only the newest ~55ms (lower amplitude)
    let transition_idx = 5500;

    let mut buffer = Vec::with_capacity(window_size);

    // Older samples: loud F2 pluck
    buffer.extend(synth_signal(
        sample_rate,
        transition_idx,
        &[
            (f2, 0.45),
            (f2 * 2.0, 0.50),
            (f2 * 3.0, 0.30),
            (f2 * 4.0, 0.15),
        ],
    ));

    // Newest 2692 samples (~56ms): softer G2 hammer-on
    buffer.extend(synth_signal(
        sample_rate,
        window_size - transition_idx,
        &[
            (g2, 0.22),
            (g2 * 2.0, 0.25),
            (g2 * 3.0, 0.15),
            (g2 * 4.0, 0.08),
        ],
    ));

    let frame = detector.analyze(&buffer);
    let pitch = frame
        .pitch
        .expect("Should detect new note during rapid hammer-on");

    assert_eq!(pitch.note_full, "G2");
    assert!(
        pitch.cents.abs() < 20.0,
        "G2 hammer-on cents deviation too high: {}",
        pitch.cents
    );
}

#[test]
fn parabolic_interpolation_recovers_inter_bin_frequencies() {
    let sample_rate = 48_000.0;
    let window_size = 8192;
    let fft_size = window_size * 2;
    let bin_hz = sample_rate / fft_size as f32; // ~2.9297 Hz per bin
    let mut detector = BassPitchDetector::new(sample_rate, window_size);

    // Test fractional offsets around bin 19 (~55.66 Hz, near A1)
    for offset in [-0.40_f32, -0.15, 0.0, 0.20, 0.45] {
        let target_freq = (19.0 + offset) * bin_hz;
        let signal = synth_signal(
            sample_rate,
            window_size,
            &[
                (target_freq, 0.40),
                (target_freq * 2.0, 0.45),
                (target_freq * 3.0, 0.30),
                (target_freq * 4.0, 0.15),
            ],
        );

        let pitch = detector
            .analyze(&signal)
            .pitch
            .expect("Should detect inter-bin pitch");
        let freq_error_hz = (pitch.freq - target_freq).abs();

        assert!(
            freq_error_hz < 0.35,
            "Inter-bin offset {}: expected {:.2} Hz, got {:.2} Hz (error {:.2} Hz)",
            offset,
            target_freq,
            pitch.freq,
            freq_error_hz
        );
    }
}

#[test]
fn detects_accurate_pitch_across_hardware_sample_rates() {
    let d2_freq = 73.416;

    for sample_rate in [44_100.0_f32, 48_000.0, 96_000.0] {
        // Scale window size proportionally so time window stays ~170ms at 96kHz
        let window_size = if sample_rate > 60_000.0 { 16384 } else { 8192 };
        let mut detector = BassPitchDetector::new(sample_rate, window_size);

        let signal = synth_signal(
            sample_rate,
            window_size,
            &[
                (d2_freq, 0.35),
                (d2_freq * 2.0, 0.40),
                (d2_freq * 3.0, 0.25),
                (d2_freq * 4.0, 0.15),
            ],
        );

        let pitch = detector
            .analyze(&signal)
            .pitch
            .expect("Should detect pitch at any standard sample rate");

        assert_eq!(pitch.note_full, "D2", "Failed at {} Hz", sample_rate);
        assert!(
            pitch.cents.abs() < 12.0,
            "At {} Hz sample rate, cents error too high: {}",
            sample_rate,
            pitch.cents
        );
    }
}

#[test]
fn freq_to_note_logarithmic_cents_and_rollover_math() {
    use bass_trainer::pitch::freq_to_note;

    // Exact concert references
    let (note, oct, cents) = freq_to_note(440.0);
    assert_eq!((note, oct), ("A", 4));
    assert!(cents.abs() < 1e-4);

    let (note, oct, cents) = freq_to_note(41.203445);
    assert_eq!((note, oct), ("E", 1));
    assert!(cents.abs() < 0.05);

    // +25 cents sharp of A1 (55.0 * 2^(25/1200))
    let sharp_a1 = 55.0 * 2.0_f32.powf(25.0 / 1200.0);
    let (note, oct, cents) = freq_to_note(sharp_a1);
    assert_eq!((note, oct), ("A", 1));
    assert!((cents - 25.0).abs() < 0.05);

    // -25 cents flat of A1 (55.0 * 2^(-25/1200))
    let flat_a1 = 55.0 * 2.0_f32.powf(-25.0 / 1200.0);
    let (note, oct, cents) = freq_to_note(flat_a1);
    assert_eq!((note, oct), ("A", 1));
    assert!((cents + 25.0).abs() < 0.05);
}

#[test]
fn rejects_mains_hum_and_broadband_noise_under_played_note() {
    let sample_rate = 48_000.0;
    let window_size = 8192;
    let mut detector = BassPitchDetector::new(sample_rate, window_size);

    let c2 = 65.406;
    let hum_60hz = 60.0;

    // Deterministic LCG pseudo-random noise so test is 100% reproducible
    let mut seed: u32 = 0x1234_5678;
    let signal: Vec<f32> = (0..window_size)
        .map(|i| {
            let t = i as f32 / sample_rate;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = ((seed >> 9) as f32 / (1u32 << 23) as f32 - 1.0) * 0.04;

            // Played C2 with harmonics + 60Hz single-sine pickup hum
            let note_sig = 0.25 * (2.0 * std::f32::consts::PI * c2 * t).sin()
                + 0.30 * (2.0 * std::f32::consts::PI * c2 * 2.0 * t).sin()
                + 0.20 * (2.0 * std::f32::consts::PI * c2 * 3.0 * t).sin()
                + 0.10 * (2.0 * std::f32::consts::PI * c2 * 4.0 * t).sin();
            let hum_sig = 0.12 * (2.0 * std::f32::consts::PI * hum_60hz * t).sin();

            note_sig + hum_sig + noise
        })
        .collect();

    let pitch = detector
        .analyze(&signal)
        .pitch
        .expect("Should lock onto C2 despite 60Hz hum and noise");

    assert_eq!(pitch.note_full, "C2");
    assert!(pitch.cents.abs() < 15.0);
}

#[test]
fn handles_short_buffers_and_closes_gate_after_decay() {
    let sample_rate = 48_000.0;
    let window_size = 8192;
    let mut detector = BassPitchDetector::new(sample_rate, window_size);

    // 1. Undersized buffer must return None without panicking
    let short = vec![0.5_f32; 1024];
    let frame = detector.analyze(&short);
    assert!(frame.pitch.is_none());

    // 2. Loud note in first 5000 samples followed by silence in newest 3192 samples
    let mut decaying = synth_signal(sample_rate, 5000, &[(82.407, 0.5), (164.814, 0.5)]);
    decaying.extend(vec![0.0_f32; window_size - 5000]);

    let frame = detector.analyze(&decaying);
    assert!(
        frame.pitch.is_none(),
        "Gate should close once newest 2048 samples are silent"
    );
    assert!(frame.spectrum.iter().all(|&v| v == 0));
}

#[test]
fn detects_highest_fretboard_note_g3_accurately() {
    let sample_rate = 48_000.0;
    let window_size = 8192;
    let mut detector = BassPitchDetector::new(sample_rate, window_size);

    let g3 = 195.998; // 12th fret G string
    let signal = synth_signal(
        sample_rate,
        window_size,
        &[
            (g3, 0.40),
            (g3 * 2.0, 0.35),
            (g3 * 3.0, 0.25),
            (g3 * 4.0, 0.15),
        ],
    );

    let pitch = detector
        .analyze(&signal)
        .pitch
        .expect("Should detect G3 at 12th fret");

    assert_eq!(pitch.note_full, "G3");
    assert!(pitch.cents.abs() < 10.0);
}
