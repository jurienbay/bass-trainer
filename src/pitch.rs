use rustfft::{FftPlanner, num_complex::Complex};
use std::f32::consts::PI;

#[derive(Debug, Clone)]
pub struct DetectedPitch {
    pub note_full: String,
    pub freq: f32,
    pub cents: f32,
}

#[derive(Debug, Clone)]
pub struct AudioFrame {
    pub pitch: Option<DetectedPitch>,
    pub spectrum: Vec<u64>, // Normalized 0..=100 bass bins (30 Hz - 400 Hz)
}

pub struct BassPitchDetector {
    sample_rate: f32,
    window_size: usize, // 8192 captured samples
    fft_size: usize,    // 16384 (2x zero-padded for 2.93 Hz bin resolution)
    window: Vec<f32>,
    planner: FftPlanner<f32>,
}

impl BassPitchDetector {
    pub fn new(sample_rate: f32, window_size: usize) -> Self {
        // Right-skewed Hann window (u = x^3.5):
        // Peaks at x ≈ 0.82 (newest ~31ms) while tapering smoothly to 0 at both ends,
        // letting rapid hammer-ons overtake older plucked notes without spectral leakage.
        let window = (0..window_size)
            .map(|i| {
                let x = i as f32 / (window_size - 1) as f32;
                let u = x.powf(3.5);
                0.5 * (1.0 - (2.0 * PI * u).cos())
            })
            .collect();

        Self {
            sample_rate,
            window_size,
            fft_size: window_size * 2,
            window,
            planner: FftPlanner::new(),
        }
    }

    pub fn analyze(&mut self, samples: &[f32]) -> AudioFrame {
        let bin_hz = self.sample_rate / self.fft_size as f32;
        let min_bin = (30.0 / bin_hz).floor() as usize;
        let max_bin = (400.0 / bin_hz).ceil() as usize;

        if samples.len() < self.window_size {
            return AudioFrame {
                pitch: None,
                spectrum: vec![0; max_bin.saturating_sub(min_bin) + 1],
            };
        }

        // Apply Hann window to 8192 samples, then zero-pad to 16384
        let mut buffer = vec![Complex::new(0.0, 0.0); self.fft_size];
        for (i, (&s, &w)) in samples[..self.window_size]
            .iter()
            .zip(&self.window)
            .enumerate()
        {
            buffer[i] = Complex::new(s * w, 0.0);
        }

        let fft = self.planner.plan_fft_forward(self.fft_size);
        fft.process(&mut buffer);

        let half_size = self.fft_size / 2;
        let mags: Vec<f32> = buffer[..half_size]
            .iter()
            .map(|c| c.norm().max(1e-6))
            .collect();

        // Build normalized 0..=100 spectrum for 30 Hz - 400 Hz
        let end_bin = max_bin.min(half_size - 1);
        let bass_slice = &mags[min_bin..=end_bin];
        let peak_mag = bass_slice.iter().copied().fold(1.0_f32, f32::max);
        let spectrum: Vec<u64> = bass_slice
            .iter()
            .map(|&m| ((m / peak_mag) * 100.0).round() as u64)
            .collect();

        // Measure RMS on the newest 2048 samples (~42ms) so quiet hammer-ons don't get gated out
        let recent_start = self.window_size.saturating_sub(2048);
        let recent_slice = &samples[recent_start..self.window_size];
        let rms =
            (recent_slice.iter().map(|s| s * s).sum::<f32>() / recent_slice.len() as f32).sqrt();
        // Noise gate via RMS
        if rms < 0.008 {
            return AudioFrame {
                pitch: None,
                spectrum: vec![0; spectrum.len()],
            };
        }

        // Harmonic Product Spectrum (4 harmonics)
        let harmonics = 4;
        let max_hps_bin = half_size / harmonics;
        let mut hps = vec![0.0_f32; max_hps_bin];

        for k in 1..max_hps_bin {
            hps[k] = mags[k] * mags[2 * k] * mags[3 * k] * mags[4 * k];
        }

        let search_max = end_bin.min(max_hps_bin - 2);
        let pitch = hps[min_bin..=search_max]
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap())
            .map(|(peak_idx, _)| {
                let k = peak_idx + min_bin;
                let y0 = hps[k - 1].ln();
                let y1 = hps[k].ln();
                let y2 = hps[k + 1].ln();
                let delta = 0.5 * (y0 - y2) / (y0 - 2.0 * y1 + y2);

                let exact_bin = k as f32 + delta.clamp(-0.5, 0.5);
                let freq = exact_bin * bin_hz;
                let (note_name, octave, cents) = freq_to_note(freq);

                DetectedPitch {
                    note_full: format!("{}{}", note_name, octave),
                    freq,
                    cents,
                }
            });

        AudioFrame { pitch, spectrum }
    }
}

pub fn freq_to_note(freq: f32) -> (&'static str, i32, f32) {
    const NOTES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let midi_float = 69.0 + 12.0 * (freq / 440.0).log2();
    let midi_round = midi_float.round() as i32;
    let cents = (midi_float - midi_round as f32) * 100.0;
    let note_idx = midi_round.rem_euclid(12) as usize;
    let octave = (midi_round / 12) - 1;
    (NOTES[note_idx], octave, cents)
}
