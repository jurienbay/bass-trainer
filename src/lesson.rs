use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::{fs, path::Path};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ProgressStore {
    pub completed_ids: HashSet<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    pub difficulty: String,
    pub tempo_bpm: u16,
    pub description: String,
    pub steps: Vec<LessonStep>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LessonStep {
    pub note: String,       // e.g., "C2", "F#1", "Bb2"
    pub string: Option<u8>, // 1=G, 2=D, 3=A, 4=E
    pub fret: Option<u8>,   // 0..=12
    pub technique: Option<Technique>,
    pub hint: Option<String>,
}

impl LessonStep {
    /// Fills in missing `string` and/or `fret` values from `self.note` (standard EADG tuning, frets 0..=12).
    pub fn resolve_position(&mut self) {
        let Some(target_midi) = note_to_midi(&self.note) else {
            return;
        };

        // Open string MIDI numbers: (string_num, open_midi)
        // Ordered 4 -> 1 so lower frets on lower strings are preferred first
        const STRINGS: [(u8, i32); 4] = [
            (4, 28), // E1
            (3, 33), // A1
            (2, 38), // D2
            (1, 43), // G2
        ];

        match (self.string, self.fret) {
            (Some(_), Some(_)) => {} // Already explicitly specified in YAML
            (Some(s), None) => {
                if let Some(&(_, open_midi)) = STRINGS.iter().find(|&&(num, _)| num == s) {
                    let f = target_midi - open_midi;
                    if (0..=12).contains(&f) {
                        self.fret = Some(f as u8);
                    }
                }
            }
            (None, Some(f)) => {
                if let Some(&(s, _)) = STRINGS
                    .iter()
                    .find(|&&(_, open_midi)| open_midi + (f as i32) == target_midi)
                {
                    self.string = Some(s);
                }
            }
            (None, None) => {
                // Pick the playable position on frets 0..=12 with the lowest fret number
                let best = STRINGS
                    .iter()
                    .filter_map(|&(s, open_midi)| {
                        let f = target_midi - open_midi;
                        if (0..=12).contains(&f) {
                            Some((s, f as u8))
                        } else {
                            None
                        }
                    })
                    .min_by_key(|&(_, f)| f);

                if let Some((s, f)) = best {
                    self.string = Some(s);
                    self.fret = Some(f);
                }
            }
        }
    }
}

/// Converts note names like "C2", "F#1", or "Bb2" into MIDI note numbers (C4 = 60, E1 = 28).
pub fn note_to_midi(note: &str) -> Option<i32> {
    let s = note.trim();
    if s.len() < 2 {
        return None;
    }

    let mut chars = s.chars();
    let base = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };

    let rest = chars.as_str();
    let (accidental, octave_str) = if let Some(stripped) = rest.strip_prefix('#') {
        (1, stripped)
    } else if let Some(stripped) = rest.strip_prefix('b') {
        (-1, stripped)
    } else {
        (0, rest)
    };

    let octave: i32 = octave_str.parse().ok()?;
    Some((octave + 1) * 12 + base + accidental)
}

impl Lesson {
    pub fn load_directory<P: AsRef<Path>>(dir: P) -> Vec<Self> {
        let mut lessons = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("yml" | "yaml")
                ) && let Ok(content) = fs::read_to_string(&path)
                    && let Ok(mut lesson) = serde_yml::from_str::<Lesson>(&content)
                    && !lesson.steps.is_empty()
                {
                    for step in &mut lesson.steps {
                        step.resolve_position();
                    }
                    lessons.push(lesson);
                }
            }
        }
        lessons.sort_by(|a, b| a.id.cmp(&b.id));
        lessons
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Technique {
    Pluck,
    Slap,
    Pop,
    Hammer,
    #[serde(alias = "PULL_OFF", alias = "PULL-OFF")]
    PullOff,
    Slide,
}

impl Technique {
    /// Short 1-character badge for the 4-char fretboard cell
    pub fn short_icon(self) -> &'static str {
        match self {
            Technique::Pluck => "",
            Technique::Slap => "S",
            Technique::Pop => "P",
            Technique::Hammer => "H",
            Technique::PullOff => "p",
            Technique::Slide => "/",
        }
    }

    /// Full label for the Pitch & Progress banner
    pub fn label(self) -> &'static str {
        match self {
            Technique::Pluck => "PLUCK",
            Technique::Slap => "SLAP (Thumb)",
            Technique::Pop => "POP (Index)",
            Technique::Hammer => "HAMMER-ON",
            Technique::PullOff => "PULL-OFF",
            Technique::Slide => "SLIDE",
        }
    }
}

impl ProgressStore {
    const FILE_PATH: &'static str = "progress.yml";

    pub fn load() -> Self {
        fs::read_to_string(Self::FILE_PATH)
            .ok()
            .and_then(|content| serde_yml::from_str(&content).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(yaml) = serde_yml::to_string(self) {
            let _ = fs::write(Self::FILE_PATH, yaml);
        }
    }

    pub fn mark_completed(&mut self, lesson_id: &str) {
        if self.completed_ids.insert(lesson_id.to_string()) {
            self.save();
        }
    }

    pub fn is_completed(&self, lesson_id: &str) -> bool {
        self.completed_ids.contains(lesson_id)
    }

    pub fn unmark_completed(&mut self, lesson_id: &str) {
        if self.completed_ids.remove(lesson_id) {
            self.save();
        }
    }
}
