pub mod ui;

use bass_trainer::{
    audio::AudioEngine,
    lesson::{Lesson, ProgressStore},
    pitch::{AudioFrame, DetectedPitch},
};

use crossterm::event::{self, Event, KeyCode};
use ratatui::DefaultTerminal;
use std::time::{Duration, Instant};

pub(crate) struct App {
    pub lessons: Vec<Lesson>,
    pub lesson_idx: usize,
    pub step_idx: usize,
    pub hold_frames: u8,
    pub wrong_frames: u8,
    pub streak: u32,
    pub best_streak: u32,
    pub last_note_time: Instant,
    pub current_pitch: Option<DetectedPitch>,
    pub display_cents: Option<f32>,
    pub flash_frames: u8,
    pub frame_count: usize,
    pub completed: bool,
    pub device_name: String,
    pub spectrum: Vec<u64>,
    pub show_lesson_menu: bool,
    pub menu_idx: usize,
    pub beat_start: Instant,
    pub metronome_active: bool,
    pub free_play: bool,
    pub progress: ProgressStore,
}

impl App {
    fn new(lessons: Vec<Lesson>, device_name: String) -> Self {
        Self {
            lessons,
            lesson_idx: 0,
            step_idx: 0,
            hold_frames: 0,
            wrong_frames: 0,
            streak: 0,
            best_streak: 0,
            last_note_time: Instant::now(),
            current_pitch: None,
            display_cents: None,
            flash_frames: 0,
            frame_count: 0,
            completed: false,
            device_name,
            spectrum: vec![0; 64],
            show_lesson_menu: false,
            menu_idx: 0,
            beat_start: Instant::now(),
            metronome_active: true,
            free_play: false,
            progress: ProgressStore::load(),
        }
    }

    fn on_tick(&mut self) {
        self.frame_count = self.frame_count.wrapping_add(1);
        if self.flash_frames > 0 {
            self.flash_frames -= 1;
        }

        for val in &mut self.spectrum {
            *val = val.saturating_sub(8);
        }

        // Smoothly interpolate the tuner needle toward the detected cents
        match (self.current_pitch.as_ref(), self.display_cents) {
            (Some(p), Some(curr)) => {
                self.display_cents = Some(curr + (p.cents - curr) * 0.35);
            }
            (Some(p), None) => {
                self.display_cents = Some(p.cents);
            }
            (None, _) => {
                self.display_cents = None;
            }
        }
    }

    fn toggle_free_play(&mut self) {
        self.free_play = !self.free_play;
        self.hold_frames = 0;
    }

    fn update_audio(&mut self, frame: AudioFrame) {
        // Smooth peak-hold blend for the Sparkline bars
        if self.spectrum.len() != frame.spectrum.len() {
            self.spectrum = frame.spectrum;
        } else {
            for (curr, next) in self.spectrum.iter_mut().zip(frame.spectrum.iter()) {
                *curr = (*next).max(curr.saturating_sub(12));
            }
        }

        if frame.pitch.is_some() {
            self.last_note_time = Instant::now();
        }

        self.current_pitch = frame.pitch.clone();

        // In Free-Play mode, don't advance lesson steps
        if self.free_play || self.completed {
            return;
        }

        let step = &self.current_lesson().steps[self.step_idx];
        let target_note = &step.note;

        // Legato techniques settle fast (2 frames); percussive slaps/pops forgive click transients
        let required_hold = self.required_hold();
        let wrong_tolerance = match step.technique {
            Some(
                bass_trainer::lesson::Technique::Hammer
                | bass_trainer::lesson::Technique::PullOff
                | bass_trainer::lesson::Technique::Slide,
            ) => 8,
            Some(bass_trainer::lesson::Technique::Slap | bass_trainer::lesson::Technique::Pop) => {
                10
            }
            _ => 6,
        };

        if let Some(p) = frame.pitch {
            if &p.note_full == target_note && p.cents.abs() <= 35.0 {
                self.wrong_frames = 0;
                self.hold_frames += 1;
                if self.hold_frames >= required_hold {
                    self.hold_frames = 0;
                    self.flash_frames = 8;
                    self.streak += 1;
                    self.best_streak = self.best_streak.max(self.streak);

                    if self.step_idx + 1 < self.current_lesson().steps.len() {
                        self.step_idx += 1;
                    } else {
                        self.completed = true;
                        let id = self.current_lesson().id.clone();
                        self.progress.mark_completed(&id);
                    }
                }
            } else {
                self.hold_frames = 0;
                self.wrong_frames = self.wrong_frames.saturating_add(1);
                if self.wrong_frames >= wrong_tolerance {
                    self.streak = 0;
                }
            }
        } else {
            self.hold_frames = 0;
            self.wrong_frames = 0;
        }
    }

    pub fn required_hold(&self) -> u8 {
        match self.current_lesson().steps[self.step_idx].technique {
            Some(
                bass_trainer::lesson::Technique::Hammer
                | bass_trainer::lesson::Technique::PullOff
                | bass_trainer::lesson::Technique::Slide,
            ) => 2,
            _ => 3,
        }
    }

    pub fn metronome_state(&self) -> (usize, f64) {
        if !self.metronome_active {
            return (0, 1.0);
        }
        let bpm = self.current_lesson().tempo_bpm.max(20) as f64;
        let beats_elapsed = self.beat_start.elapsed().as_secs_f64() * (bpm / 60.0);
        let beat_idx = (beats_elapsed.floor() as usize) % 4;
        let phase = beats_elapsed.fract();
        (beat_idx, phase)
    }

    fn toggle_metronome(&mut self) {
        self.metronome_active = !self.metronome_active;
        if self.metronome_active {
            self.beat_start = Instant::now(); // Restart cleanly on Beat 1
        }
    }

    fn reset_lesson(&mut self) {
        self.step_idx = 0;
        self.hold_frames = 0;
        self.wrong_frames = 0;
        self.streak = 0;
        self.flash_frames = 0;
        self.completed = false;
        self.beat_start = Instant::now();
    }

    pub fn current_lesson(&self) -> &Lesson {
        &self.lessons[self.lesson_idx]
    }

    fn next_lesson(&mut self) {
        self.lesson_idx = (self.lesson_idx + 1) % self.lessons.len();
        self.menu_idx = self.lesson_idx;
        self.reset_lesson();
    }

    fn toggle_lesson_menu(&mut self) {
        self.show_lesson_menu = !self.show_lesson_menu;
        if self.show_lesson_menu {
            self.menu_idx = self.lesson_idx;
        }
    }

    fn menu_up(&mut self) {
        if self.menu_idx == 0 {
            self.menu_idx = self.lessons.len() - 1;
        } else {
            self.menu_idx -= 1;
        }
    }

    fn menu_down(&mut self) {
        self.menu_idx = (self.menu_idx + 1) % self.lessons.len();
    }

    fn confirm_menu_selection(&mut self) {
        self.lesson_idx = self.menu_idx;
        self.show_lesson_menu = false;
        self.reset_lesson();
    }

    fn clear_current_progress(&mut self) {
        let id = self.current_lesson().id.clone();
        self.progress.unmark_completed(&id);
        self.reset_lesson();
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let lessons_dir = if std::path::Path::new("lessons").exists() {
        "lessons"
    } else {
        "/usr/share/bass-trainer/lessons"
    };
    let lessons = Lesson::load_directory(lessons_dir);
    if lessons.is_empty() {
        return Err("No .yml lesson files found in lessons directory".into());
    }

    let audio = AudioEngine::start()?;
    let mut app = App::new(lessons, audio.device_name.clone());

    // Automatically enables raw mode, enters alternate screen, and installs a panic hook
    let mut terminal = ratatui::init();
    let app_result = run_app(&mut terminal, &mut app, &audio);
    ratatui::restore();

    app_result
}

fn run_app(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    audio: &AudioEngine,
) -> Result<(), Box<dyn std::error::Error>> {
    let tick_rate = Duration::from_millis(25);
    let mut last_tick = Instant::now();

    loop {
        while let Ok(frame) = audio.frame_rx.try_recv() {
            app.update_audio(frame);
        }

        terminal.draw(|f| ui::draw(f, app))?;

        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)?
            && let Event::Key(key) = event::read()?
        {
            if app.show_lesson_menu {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('l') | KeyCode::Char('q') => {
                        app.show_lesson_menu = false;
                    }
                    KeyCode::Up | KeyCode::Char('k') => app.menu_up(),
                    KeyCode::Down | KeyCode::Char('j') => app.menu_down(),
                    KeyCode::Enter => app.confirm_menu_selection(),
                    _ => {}
                }
            } else {
                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Char('r') => app.reset_lesson(),
                    KeyCode::Char('n') => app.next_lesson(),
                    KeyCode::Char('l') => app.toggle_lesson_menu(),
                    KeyCode::Char('m') => app.toggle_metronome(),
                    KeyCode::Char('c') => app.clear_current_progress(),
                    KeyCode::Char('f') => app.toggle_free_play(),
                    _ => {}
                }
            }
        }

        if last_tick.elapsed() >= tick_rate {
            app.on_tick();
            last_tick = Instant::now();
        }
    }

    Ok(())
}
