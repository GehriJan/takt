use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::domain::{Accent, Bar, Tempo};
use crate::tui::keymap::Action;

fn visual_app() -> App {
    let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
    App::new(controller, None)
}

fn sample_setlist_app(path: PathBuf) -> App {
    let setlist = Setlist::new(
        "Friday Gig",
        vec![
            Preset::new("Opener", Tempo::new(120.0).unwrap(), Bar::four_four()),
            Preset::new(
                "Balkan 7/8",
                Tempo::new(144.0).unwrap(),
                Bar::new("7/8".parse().unwrap())
                    .with_grouping("2+2+3".parse().unwrap())
                    .unwrap(),
            ),
            Preset::new(
                "Ballad",
                Tempo::new(72.0).unwrap(),
                Bar::new("3/4".parse().unwrap()),
            ),
        ],
    );
    let controller =
        PlaybackController::visual_only(setlist.presets[0].tempo, setlist.presets[0].bar, None);
    App::with_options(
        controller,
        TuiOptions {
            setlist: SetlistSession {
                active_setlist: setlist,
                active_source: SetlistSource::ExternalFile { path },
                active_preset_index: Some(0),
                ..SetlistSession::default()
            },
            ..TuiOptions::default()
        },
    )
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

#[test]
fn transport_tempo_mute_pendulum_help_and_quit_keys_work() {
    let mut app = visual_app();
    assert!(!app.controller().is_playing());

    app.handle_key(press(KeyCode::Char(' ')));
    assert!(app.controller().is_playing());

    app.handle_key(press(KeyCode::Char('k')));
    assert_eq!(app.controller().tempo().bpm(), 121.0);

    app.handle_key(press(KeyCode::Char('K')));
    assert_eq!(app.controller().tempo().bpm(), 126.0);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.controller().tempo().bpm(), 125.0);

    app.handle_key(press(KeyCode::Char('J')));
    assert_eq!(app.controller().tempo().bpm(), 120.0);

    app.handle_key(press(KeyCode::Char(']')));
    assert_eq!(app.controller().tempo().bpm(), 120.1);

    app.handle_key(press(KeyCode::Char('[')));
    assert_eq!(app.controller().tempo().bpm(), 120.0);

    app.handle_key(press(KeyCode::Char('m')));
    assert!(app.controller().is_muted());
    assert!(app.controller().is_playing());

    assert!(app.show_pendulum());
    app.handle_key(press(KeyCode::Char('P')));
    assert!(!app.show_pendulum());

    app.handle_key(press(KeyCode::Char('?')));
    assert!(app.show_help());
    app.handle_key(press(KeyCode::Esc));
    assert!(!app.show_help());

    app.handle_key(press(KeyCode::Char('q')));
    assert!(app.should_quit());
}

#[test]
fn numbered_panes_tab_and_vim_directional_navigation_switch_focus() {
    let mut app = visual_app();
    assert_eq!(app.focused_pane(), Pane::Metronome);

    app.handle_key(press(KeyCode::Char('2')));
    assert_eq!(app.focused_pane(), Pane::Rhythm);

    app.handle_key(ctrl('j'));
    assert_eq!(app.focused_pane(), Pane::Setlist);

    app.handle_key(ctrl('j'));
    assert_eq!(app.focused_pane(), Pane::Sound);

    app.handle_key(ctrl('k'));
    assert_eq!(app.focused_pane(), Pane::Setlist);

    app.handle_key(ctrl('k'));
    assert_eq!(app.focused_pane(), Pane::Rhythm);

    app.handle_key(ctrl('h'));
    assert_eq!(app.focused_pane(), Pane::Metronome);

    app.handle_key(press(KeyCode::Tab));
    assert_eq!(app.focused_pane(), Pane::Rhythm);
    app.handle_key(press(KeyCode::Tab));
    assert_eq!(app.focused_pane(), Pane::Setlist);
    app.handle_key(press(KeyCode::Tab));
    assert_eq!(app.focused_pane(), Pane::Sound);

    app.handle_key(press(KeyCode::Char('3')));
    assert_eq!(app.focused_pane(), Pane::Setlist);

    // Global transport keys remain active even while Setlist pane is focused.
    app.handle_key(press(KeyCode::Char(' ')));
    assert!(app.controller().is_playing());
    app.handle_key(press(KeyCode::Char('m')));
    assert!(app.controller().is_muted());
}

#[test]
fn setlist_stepping_queues_next_bar_while_playing_and_never_auto_saves() {
    let tmp = std::env::temp_dir().join("takt-test-explicit-save-only.yaml");
    let _ = std::fs::remove_file(&tmp);

    let mut app = sample_setlist_app(tmp.clone());
    assert_eq!(app.active_preset_index(), Some(0));
    assert!(!app.is_setlist_dirty());

    // Start playing at 120 BPM (4/4 = 2000 ms Bar) and press `n` for Balkan 7/8.
    app.handle_key(press(KeyCode::Char(' ')));
    app.tick(Duration::from_millis(500));
    app.handle_key(press(KeyCode::Char('n')));

    assert!(app.controller().is_change_pending());
    assert_eq!(app.active_preset_index(), Some(0));
    assert_eq!(app.pending_preset_index(), Some(1));
    assert_eq!(app.controller().bar().meter().to_string(), "4/4");

    // Crossing Bar 1 promotes Balkan 7/8.
    app.tick(Duration::from_millis(1_600));
    assert!(!app.controller().is_change_pending());
    assert_eq!(app.active_preset_index(), Some(1));
    assert_eq!(app.pending_preset_index(), None);
    assert_eq!(app.controller().bar().meter().to_string(), "7/8");
    assert_eq!(app.controller().tempo().bpm(), 144.0);

    // Reorder and add a Preset in Pane 3 -> marks dirty, does NOT write to disk yet!
    app.handle_key(press(KeyCode::Char('3')));
    app.handle_key(press(KeyCode::Char('<')));
    assert!(app.is_setlist_dirty());
    assert!(!tmp.exists());

    app.handle_key(press(KeyCode::Char('a')));
    for c in "Encore".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(app.active_setlist().len(), 4);
    assert!(app.is_setlist_dirty());
    assert!(!tmp.exists());

    // Explicit Save (`s`) writes the external YAML file and clears dirty.
    app.handle_key(press(KeyCode::Char('s')));
    assert!(!app.is_setlist_dirty());
    assert!(tmp.exists());
    let saved = std::fs::read_to_string(&tmp).unwrap();
    assert!(saved.contains("Encore"));

    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn cycling_discovered_setlists_skips_invalid_yaml_instead_of_getting_stuck() {
    let dir = std::env::temp_dir().join("takt-test-skip-broken-setlist");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let broken = dir.join("01-broken.yaml");
    let valid = dir.join("02-valid.yaml");
    std::fs::write(&broken, "presets:\n  - [invalid").unwrap();
    std::fs::write(
        &valid,
        "name: \"Valid Set\"\npresets:\n  - name: \"Song One\"\n    tempo: 118\n",
    )
    .unwrap();

    let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
    let mut app = App::with_options(
        controller,
        TuiOptions {
            setlist: SetlistSession {
                discovered_setlists: vec![
                    SetlistFileInfo {
                        path: broken,
                        display_name: "01-broken".to_owned(),
                    },
                    SetlistFileInfo {
                        path: valid,
                        display_name: "02-valid".to_owned(),
                    },
                ],
                ..SetlistSession::default()
            },
            ..TuiOptions::default()
        },
    );

    app.handle_key(press(KeyCode::Char('3')));
    app.handle_key(press(KeyCode::Char('l')));
    assert_eq!(app.active_setlist().name, "Valid Set");
    assert!(app.status_notice().unwrap().contains("skipped"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_view_toggles_without_interrupting_playback_and_keeps_transport_and_setlist_keys() {
    let mut app = sample_setlist_app(PathBuf::from("/tmp/unused-live-test.yaml"));
    assert_eq!(app.view_mode(), ViewMode::Rehearsal);

    app.handle_key(press(KeyCode::Char(' ')));
    app.tick(Duration::from_millis(400));
    let phase_before = app.snapshot().bar_phase;

    // Toggle into Live View: playback and exact phase continue uninterrupted.
    app.handle_key(press(KeyCode::Char('v')));
    assert_eq!(app.view_mode(), ViewMode::Live);
    assert!(app.controller().is_playing());
    assert!((app.snapshot().bar_phase - phase_before).abs() < 1e-9);

    // Tempo j/k, Shift, mute, and n/p all work identically in Live View.
    app.handle_key(press(KeyCode::Char('k')));
    assert_eq!(app.controller().tempo().bpm(), 121.0);
    app.handle_key(press(KeyCode::Char('K')));
    assert_eq!(app.controller().tempo().bpm(), 126.0);
    app.handle_key(press(KeyCode::Char('m')));
    assert!(app.controller().is_muted());
    app.handle_key(press(KeyCode::Char('n')));
    assert_eq!(app.pending_preset_index(), Some(1));

    // Toggle back to Rehearsal View seamlessly.
    app.handle_key(press(KeyCode::Char('v')));
    assert_eq!(app.view_mode(), ViewMode::Rehearsal);
    assert!(app.controller().is_playing());
}

#[test]
fn rhythm_pane_edits_meter_grouping_beat_unit_subdivision_swing_and_accents() {
    let mut app = visual_app();
    app.handle_key(press(KeyCode::Char('2')));

    app.handle_key(press(KeyCode::Enter));
    for c in "7/8".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(app.controller().bar().meter().to_string(), "7/8");

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.rhythm_field(), RhythmField::Grouping);
    app.handle_key(press(KeyCode::Char('l')));
    assert_eq!(app.controller().bar().grouping().to_string(), "2+2+3");

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.rhythm_field(), RhythmField::BeatUnit);
    let before_unit = app.controller().bar().beat_unit();
    app.handle_key(press(KeyCode::Char('h')));
    assert_ne!(app.controller().bar().beat_unit(), before_unit);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.rhythm_field(), RhythmField::Subdivision);
    app.handle_key(press(KeyCode::Char('l')));
    assert_eq!(app.controller().bar().subdivision().count(), 2);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.rhythm_field(), RhythmField::Swing);
    app.handle_key(press(KeyCode::Char('L')));
    assert_eq!(app.controller().bar().swing().to_string(), "55%");

    app.handle_key(press(KeyCode::Char(' ')));
    app.tick(Duration::from_millis(100));

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.rhythm_field(), RhythmField::Accents);
    app.handle_key(press(KeyCode::Char('l')));
    assert_eq!(app.accent_cursor(), 1);
    let before_accent = app.controller().bar().accent_at(1);
    app.handle_key(press(KeyCode::Enter));
    assert!(!app.controller().is_change_pending());
    assert_eq!(
        app.controller().bar().accent_at(1),
        before_accent.cycle_next()
    );

    app.handle_key(press(KeyCode::Char('k')));
    app.handle_key(press(KeyCode::Char('k')));
    assert_eq!(app.rhythm_field(), RhythmField::Subdivision);
    app.handle_key(press(KeyCode::Char('l')));
    assert!(app.controller().is_change_pending());
    assert_eq!(app.controller().bar().subdivision().count(), 2);
    assert_eq!(app.controller().edited_bar().subdivision().count(), 3);
}

#[test]
fn sound_pane_cycles_kits_and_adjusts_mix_volumes() {
    let mut app = visual_app();
    app.handle_key(press(KeyCode::Char('4')));
    assert_eq!(app.sound_field(), SoundField::SoundKit);

    app.handle_key(press(KeyCode::Char('l')));
    assert_eq!(app.controller().active_kit_id(), "mechanical");

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.sound_field(), SoundField::MasterVolume);
    app.handle_key(press(KeyCode::Char('h')));
    assert!((app.controller().mix().master - 0.95).abs() < 1e-5);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.sound_field(), SoundField::BeatVolume);
    app.handle_key(press(KeyCode::Char('L')));
    assert!((app.controller().mix().beat - 1.10).abs() < 1e-5);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.sound_field(), SoundField::SubdivisionVolume);
    app.handle_key(press(KeyCode::Char('h')));
    assert!((app.controller().mix().subdivision - 0.95).abs() < 1e-5);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.sound_field(), SoundField::AudioDevice);
    app.handle_key(press(KeyCode::Enter));
    assert!(app.status_notice().unwrap().contains("visual-only"));
}

#[test]
fn tap_tempo_updates_tempo_without_auto_starting_playback() {
    let mut app = visual_app();
    assert!(!app.controller().is_playing());

    app.handle_key(press(KeyCode::Char('t')));
    app.tick(Duration::from_millis(400));
    app.handle_key(press(KeyCode::Char('t')));
    app.tick(Duration::from_millis(400));
    app.handle_key(press(KeyCode::Char('t')));

    assert_eq!(app.controller().tempo().bpm(), 150.0);
    assert!(!app.controller().is_playing());
    assert_eq!(app.active_tap_count(), 3);
}

#[test]
fn inline_numeric_tempo_entry_validates_and_applies_at_tenth_precision() {
    let mut app = visual_app();
    app.handle_key(press(KeyCode::Char('b')));
    assert!(app.text_input().is_some());

    for c in "999".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    app.handle_key(press(KeyCode::Enter));
    assert!(app.text_input().unwrap().error.is_some());
    assert_eq!(app.controller().tempo().bpm(), 120.0);

    for _ in 0..3 {
        app.handle_key(press(KeyCode::Backspace));
    }
    for c in "134.59".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    assert_eq!(app.text_input().unwrap().buffer, "134.5");
    app.handle_key(press(KeyCode::Enter));
    assert!(app.text_input().is_none());
    assert_eq!(app.controller().tempo().bpm(), 134.5);

    app.handle_key(press(KeyCode::Char('b')));
    app.handle_key(press(KeyCode::Char('8')));
    app.handle_key(press(KeyCode::Char('0')));
    app.handle_key(press(KeyCode::Esc));
    assert!(app.text_input().is_none());
    assert_eq!(app.controller().tempo().bpm(), 134.5);
}

#[test]
fn accent_reset_restores_grouping_defaults() {
    let mut app = visual_app();
    app.handle_key(press(KeyCode::Char('2')));
    for _ in 0..5 {
        app.handle_key(press(KeyCode::Char('j')));
    }
    assert_eq!(app.rhythm_field(), RhythmField::Accents);
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(app.controller().bar().accent_at(0), Accent::Medium);
    app.handle_key(press(KeyCode::Char('r')));
    assert_eq!(app.controller().bar().accent_at(0), Accent::Strong);
}

#[test]
fn theme_picker_previews_live_applies_on_enter_and_reverts_on_esc() {
    let mut app = visual_app();
    assert_eq!(app.theme().name, "default");

    app.handle_key(press(KeyCode::Char('T')));
    assert!(app.theme_picker().is_some());
    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.theme().name, "gruvbox-dark");
    app.handle_key(press(KeyCode::Esc));
    assert!(app.theme_picker().is_none());
    assert_eq!(app.theme().name, "default");

    app.handle_key(press(KeyCode::Char('T')));
    app.handle_key(press(KeyCode::Char('j')));
    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.theme().name, "tokyonight");
    app.handle_key(press(KeyCode::Enter));
    assert!(app.theme_picker().is_none());
    assert_eq!(app.theme().name, "tokyonight");
}

#[test]
fn remapping_tempo_keys_preserves_pane_row_navigation() {
    use crate::config::KeySpec;
    use std::collections::BTreeMap;

    let mut overrides = BTreeMap::new();
    overrides.insert(Action::TempoUp, vec![KeySpec::parse("w").unwrap()]);
    overrides.insert(Action::TempoDown, vec![KeySpec::parse("s").unwrap()]);
    let keymap = Keymap::from_config(&overrides);
    let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
    let mut app = App::with_options(
        controller,
        TuiOptions {
            keymap,
            ..TuiOptions::default()
        },
    );

    app.handle_key(press(KeyCode::Char('2')));
    assert_eq!(app.focused_pane(), Pane::Rhythm);
    assert_eq!(app.rhythm_field(), RhythmField::Meter);

    app.handle_key(press(KeyCode::Char('j')));
    assert_eq!(app.rhythm_field(), RhythmField::Grouping);
    app.handle_key(press(KeyCode::Char('k')));
    assert_eq!(app.rhythm_field(), RhythmField::Meter);

    app.handle_key(press(KeyCode::Char('w')));
    assert_eq!(app.controller().tempo().bpm(), 121.0);
    app.handle_key(press(KeyCode::Char('s')));
    assert_eq!(app.controller().tempo().bpm(), 120.0);
}
