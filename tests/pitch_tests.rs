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
