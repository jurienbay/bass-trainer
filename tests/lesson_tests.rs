use bass_trainer::lesson::{Lesson, LessonStep, Technique, note_to_midi};
use std::{collections::HashSet, fs, path::Path};

#[test]
fn parses_standard_sharps_and_flats_to_midi() {
    assert_eq!(note_to_midi("E1"), Some(28));
    assert_eq!(note_to_midi("A1"), Some(33));
    assert_eq!(note_to_midi("D2"), Some(38));
    assert_eq!(note_to_midi("G2"), Some(43));
    assert_eq!(note_to_midi("F#1"), Some(30));
    assert_eq!(note_to_midi("Bb1"), Some(34));
    assert_eq!(note_to_midi("invalid"), None);
}

#[test]
fn resolves_lowest_fret_when_string_and_fret_omitted() {
    let mut c2 = LessonStep {
        note: "C2".into(),
        string: None,
        fret: None,
        technique: None,
        hint: None,
    };
    c2.resolve_position();
    // C2 is fret 3 on A string (3) rather than fret 8 on E string (4)
    assert_eq!((c2.string, c2.fret), (Some(3), Some(3)));

    let mut g2 = LessonStep {
        note: "G2".into(),
        string: None,
        fret: None,
        technique: None,
        hint: None,
    };
    g2.resolve_position();
    // Open G string (string 1, fret 0) is lower than fret 5 on D string
    assert_eq!((g2.string, g2.fret), (Some(1), Some(0)));
}

#[test]
fn respects_explicit_string_override() {
    let mut g2_on_d = LessonStep {
        note: "G2".into(),
        string: Some(2), // Force D string
        fret: None,
        technique: None,
        hint: None,
    };
    g2_on_d.resolve_position();
    assert_eq!((g2_on_d.string, g2_on_d.fret), (Some(2), Some(5)));
}

#[test]
fn deserializes_yaml_lesson_and_resolves_steps() {
    let yaml = r#"
id: "test-01"
title: "Test Groove"
difficulty: "Beginner"
tempo_bpm: 100
description: "Unit test lesson"
steps:
  - note: "E1"
  - note: "C2"
    hint: "3rd fret A string"
"#;

    let mut lesson: Lesson = serde_yml::from_str(yaml).expect("Valid YAML lesson");
    for step in &mut lesson.steps {
        step.resolve_position();
    }

    assert_eq!(lesson.steps.len(), 2);
    assert_eq!(
        (lesson.steps[0].string, lesson.steps[0].fret),
        (Some(4), Some(0))
    );
    assert_eq!(
        (lesson.steps[1].string, lesson.steps[1].fret),
        (Some(3), Some(3))
    );
}

#[test]
fn deserializes_all_technique_variants_and_aliases() {
    let yaml = r#"
id: "test-techniques"
title: "Technique Coverage"
difficulty: "Intermediate"
tempo_bpm: 105
description: "Verifies every Technique enum variant and serde alias"
steps:
  - note: "E1"
    technique: "SLAP"
  - note: "E2"
    technique: "POP"
  - note: "F#2"
    technique: "HAMMER"
  - note: "E2"
    technique: "PULLOFF"
  - note: "D2"
    technique: "PULL_OFF"
  - note: "B1"
    technique: "PULL-OFF"
  - note: "D2"
    technique: "SLIDE"
  - note: "A1"
    technique: "PLUCK"
  - note: "E1"
"#;

    let lesson: Lesson =
        serde_yml::from_str(yaml).expect("Should deserialize all technique variants");

    let parsed: Vec<Option<Technique>> = lesson.steps.iter().map(|s| s.technique).collect();
    assert_eq!(
        parsed,
        vec![
            Some(Technique::Slap),
            Some(Technique::Pop),
            Some(Technique::Hammer),
            Some(Technique::PullOff),
            Some(Technique::PullOff),
            Some(Technique::PullOff),
            Some(Technique::Slide),
            Some(Technique::Pluck),
            None,
        ]
    );
}

#[test]
fn validates_all_shipped_yaml_lessons() {
    let lessons_dir = Path::new("lessons");
    assert!(
        lessons_dir.exists(),
        "lessons/ directory must exist at repository root"
    );

    let yaml_files: Vec<_> = fs::read_dir(lessons_dir)
        .expect("Failed to read lessons/ directory")
        .flatten()
        .map(|e| e.path())
        .filter(|p| matches!(p.extension().and_then(|s| s.to_str()), Some("yml" | "yaml")))
        .collect();

    assert!(
        !yaml_files.is_empty(),
        "Expected at least one .yml lesson file in lessons/"
    );

    let loaded_lessons = Lesson::load_directory(lessons_dir);
    assert_eq!(
        loaded_lessons.len(),
        yaml_files.len(),
        "Every .yml file in lessons/ must deserialize cleanly and have non-empty steps"
    );

    let mut seen_ids = HashSet::new();
    for lesson in &loaded_lessons {
        assert!(
            seen_ids.insert(&lesson.id),
            "Duplicate lesson id found: {}",
            lesson.id
        );
        assert!(
            (20..=300).contains(&lesson.tempo_bpm),
            "Lesson '{}' has unreasonable tempo_bpm: {}",
            lesson.id,
            lesson.tempo_bpm
        );

        for (idx, step) in lesson.steps.iter().enumerate() {
            assert!(
                note_to_midi(&step.note).is_some(),
                "Lesson '{}' step {} has invalid note '{}'",
                lesson.id,
                idx,
                step.note
            );
            assert!(
                matches!(step.string, Some(1..=4)),
                "Lesson '{}' step {} ('{}') failed to map to a valid string (1..=4): {:?}",
                lesson.id,
                idx,
                step.note,
                step.string
            );
            assert!(
                matches!(step.fret, Some(0..=12)),
                "Lesson '{}' step {} ('{}') failed to map to a playable fret (0..=12): {:?}",
                lesson.id,
                idx,
                step.note,
                step.fret
            );
        }
    }
}
