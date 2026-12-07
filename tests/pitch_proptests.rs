use bass_trainer::{
    lesson::note_to_midi,
    pitch::{BassPitchDetector, freq_to_note},
};
use proptest::prelude::*;
use std::f32::consts::PI;

fn synth_signal(sample_rate: f32, num_samples: usize, harmonics: &[(f32, f32)]) -> Vec<f32> {
    (0..num_samples)
        .map(|i| {
            let t = i as f32 / sample_rate;
            harmonics
                .iter()
                .map(|&(freq, amp)| amp * (2.0 * PI * freq * t).sin())
                .sum()
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(120))]

    #[test]
    fn prop_detects_any_fretboard_frequency_within_15_cents(
        freq in 41.20_f32..=196.00_f32,
        h1 in 0.20_f32..=0.55_f32,
        h2 in 0.25_f32..=0.60_f32,
        h3 in 0.15_f32..=0.45_f32,
        h4 in 0.10_f32..=0.35_f32,
    ) {
        let sample_rate = 48_000.0;
        let window_size = 8192;
        let mut detector = BassPitchDetector::new(sample_rate, window_size);

        let signal = synth_signal(
            sample_rate,
            window_size,
            &[
                (freq, h1),
                (freq * 2.0, h2),
                (freq * 3.0, h3),
                (freq * 4.0, h4),
            ],
        );

        let frame = detector.analyze(&signal);
        let pitch = frame.pitch.expect("Detector must return a pitch for valid bass signal");

        let error_cents = 1200.0 * (pitch.freq / freq).log2();

        prop_assert!(
            error_cents.abs() < 15.0,
            "Target {:.3} Hz detected as {:.3} Hz ('{}') -> error {:.2} cents (harmonics: [{:.2}, {:.2}, {:.2}, {:.2}])",
            freq,
            pitch.freq,
            pitch.note_full,
            error_cents,
            h1,
            h2,
            h3,
            h4
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(120))]

    // ... keep prop_detects_any_fretboard_frequency_within_15_cents as-is ...

    #[test]
    fn prop_midi_and_enharmonic_roundtrip_across_neck(
        midi in 28_i32..=55_i32, // E1 (28) through G3 (55)
        detune_cents in -40.0_f32..=40.0_f32,
        h1 in 0.25_f32..=0.55_f32,
        h2 in 0.25_f32..=0.60_f32,
        h3 in 0.15_f32..=0.45_f32,
    ) {
        const SHARPS: [&str; 12] = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        const FLATS: [&str; 12] = [
            "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
        ];

        // 1. Verify sharp <-> flat enharmonic equivalence in note_to_midi
        let pitch_class = midi.rem_euclid(12) as usize;
        let octave = (midi / 12) - 1;
        let sharp_name = format!("{}{}", SHARPS[pitch_class], octave);
        let flat_name = format!("{}{}", FLATS[pitch_class], octave);

        prop_assert_eq!(note_to_midi(&sharp_name), Some(midi));
        prop_assert_eq!(note_to_midi(&flat_name), Some(midi));

        // 2. Verify freq_to_note -> note_to_midi round-trip with sub-semitone detuning
        let exact_freq = 440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0);
        let detuned_freq = exact_freq * 2.0_f32.powf(detune_cents / 1200.0);

        let (parsed_note, parsed_oct, parsed_cents) = freq_to_note(detuned_freq);
        let reconstructed = format!("{}{}", parsed_note, parsed_oct);
        prop_assert_eq!(note_to_midi(&reconstructed), Some(midi));
        prop_assert!((parsed_cents - detune_cents).abs() < 0.1);

        // 3. Verify full DSP pipeline (synth -> FFT/HPS -> note_full -> note_to_midi)
        let sample_rate = 48_000.0;
        let window_size = 8192;
        let mut detector = BassPitchDetector::new(sample_rate, window_size);
        let signal = synth_signal(
            sample_rate,
            window_size,
            &[
                (exact_freq, h1),
                (exact_freq * 2.0, h2),
                (exact_freq * 3.0, h3),
                (exact_freq * 4.0, 0.15),
            ],
        );

        let pitch = detector
            .analyze(&signal)
            .pitch
            .expect("Should detect fretboard note");
        prop_assert_eq!(
            note_to_midi(&pitch.note_full),
            Some(midi),
            "MIDI {} ({}, {:.2} Hz) round-tripped to '{}'",
            midi,
            sharp_name,
            exact_freq,
            pitch.note_full
        );
    }
}
