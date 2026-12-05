use crate::pitch::{AudioFrame, BassPitchDetector};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, sync_channel},
    },
    thread,
    time::Duration,
};

pub struct AudioEngine {
    pub frame_rx: Receiver<AudioFrame>,
    pub device_name: String,
    _stream: cpal::Stream, // Keeps stream alive
}

impl AudioEngine {
    pub fn start() -> Result<Self, Box<dyn std::error::Error>> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or("No audio input device found")?;
        let device_name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "Unknown Input".into());
        let config = device.default_input_config()?;

        let sample_rate = config.sample_rate() as f32;
        let channels = config.channels() as usize;
        let fft_size = 8192;

        let ring_buffer = Arc::new(Mutex::new(VecDeque::with_capacity(fft_size * 2)));
        let ring_writer = Arc::clone(&ring_buffer);

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                config.into(),
                move |data: &[f32], _| {
                    if let Ok(mut buf) = ring_writer.lock() {
                        for frame in data.chunks(channels) {
                            if buf.len() >= fft_size {
                                buf.pop_front();
                            }
                            buf.push_back(frame[0]);
                        }
                    }
                },
                |err| eprintln!("Audio stream error: {}", err),
                None,
            )?,
            cpal::SampleFormat::I16 => device.build_input_stream(
                config.into(),
                move |data: &[i16], _| {
                    if let Ok(mut buf) = ring_writer.lock() {
                        for frame in data.chunks(channels) {
                            if buf.len() >= fft_size {
                                buf.pop_front();
                            }
                            buf.push_back(frame[0] as f32 / i16::MAX as f32);
                        }
                    }
                },
                |err| eprintln!("Audio stream error: {}", err),
                None,
            )?,
            fmt => return Err(format!("Unsupported sample format: {:?}", fmt).into()),
        };

        stream.play()?;

        let (tx, rx) = sync_channel(1);

        // Background DSP analysis thread (~40 Hz update rate)
        thread::spawn(move || {
            let mut detector = BassPitchDetector::new(sample_rate, fft_size);
            loop {
                thread::sleep(Duration::from_millis(25));
                let samples: Option<Vec<f32>> = ring_buffer.lock().ok().and_then(|buf| {
                    if buf.len() >= fft_size {
                        Some(buf.iter().copied().collect())
                    } else {
                        None
                    }
                });

                if let Some(window) = samples {
                    let frame = detector.analyze(&window);
                    let _ = tx.try_send(frame);
                }
            }
        });

        Ok(Self {
            frame_rx: rx,
            device_name,
            _stream: stream,
        })
    }
}
