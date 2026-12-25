use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::domain::{Subdivision, Swing, Tempo};
use crate::tui::backend::PlaybackController;
use crate::tui::keymap::Action;

fn render_to_string(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| render(f, app)).unwrap();
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn renders_rehearsal_view_with_numbered_panes_and_pending_indicator() {
    let bar = Bar::new("7/8".parse().unwrap())
        .with_grouping("2+2+3".parse().unwrap())
        .unwrap()
        .with_subdivision(Subdivision::new(2).unwrap())
        .with_swing(Swing::from_percent(60.0).unwrap());
    let controller = PlaybackController::visual_only(Tempo::new(128.5).unwrap(), bar, None);
    let mut app = App::new(controller, None);
    app.controller_mut().start();
    app.tick(Duration::from_millis(300));

    // Queue a Meter change mid-Bar while playing so NEXT BAR appears.
    app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));

    let screen = render_to_string(&app, 110, 30);
    assert!(screen.contains("[1] Metronome"));
    assert!(screen.contains("[2] Rhythm & Accents"));
    assert!(screen.contains("[3] Setlist & Presets"));
    assert!(screen.contains("[4] Sound Kit & Mix"));
    assert!(screen.contains("NEXT BAR"));
    assert!(screen.contains("PLAYING"));
    assert!(screen.contains("Woodblock"));
    assert!(screen.contains("Visual only"));
}

#[test]
fn renders_live_view_full_and_40x12_with_upcoming_presets_and_pending_transition() {
    use crate::domain::{Preset, Setlist};
    use crate::tui::app::{SetlistSession, TuiOptions};

    let setlist = Setlist::new(
        "Friday Gig",
        vec![
            Preset::new("Opener", Tempo::new(124.0).unwrap(), Bar::four_four()),
            Preset::new(
                "Balkan 7/8",
                Tempo::new(144.0).unwrap(),
                Bar::new("7/8".parse().unwrap()),
            ),
            Preset::new(
                "Encore",
                Tempo::new(156.0).unwrap(),
                Bar::new("3/4".parse().unwrap()),
            ),
        ],
    );
    let controller =
        PlaybackController::visual_only(setlist.presets[0].tempo, setlist.presets[0].bar, None);
    let mut app = App::with_options(
        controller,
        TuiOptions {
            view_mode: ViewMode::Live,
            setlist: SetlistSession {
                active_setlist: setlist,
                active_preset_index: Some(0),
                ..SetlistSession::default()
            },
            ..TuiOptions::default()
        },
    );
    app.controller_mut().start();
    app.tick(Duration::from_millis(300));
    // Queue next Preset while playing.
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));

    let full = render_to_string(&app, 100, 28);
    assert!(full.contains("LIVE VIEW"));
    assert!(!full.contains("[2] Rhythm & Accents"));
    assert!(full.contains("Opener"));
    assert!(full.contains("NEXT BAR: Balkan 7/8"));
    assert!(full.contains("Encore"));

    // Live View degrades gracefully at 40x12 keeping Tempo, Meter, and active Preset legible.
    let compact = render_to_string(&app, 40, 12);
    assert!(!compact.contains("Terminal too small"));
    assert!(compact.contains("124.0 BPM"));
    assert!(compact.contains("Opener"));
}

#[test]
fn degrades_gracefully_at_minimum_40x12_and_warns_below() {
    let controller = PlaybackController::visual_only(
        Tempo::default(),
        Bar::four_four(),
        Some("no audio device".to_owned()),
    );
    let mut app = App::new(controller, None);
    app.controller_mut().start();
    app.tick(Duration::from_millis(250));

    // Exactly 40x12 renders usable compact UI without "too small".
    let compact = render_to_string(&app, 40, 12);
    assert!(!compact.contains("Terminal too small"));
    assert!(compact.contains("120.0 BPM"));
    assert!(compact.contains("Audio unavailable"));

    // Focusing Pane 2 at 40x12 renders Rhythm controls cleanly.
    app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    let rhythm_compact = render_to_string(&app, 40, 12);
    assert!(rhythm_compact.contains("Meter"));
    assert!(rhythm_compact.contains("Accents"));

    // Below 40x12 shows clear resize notice.
    let tiny_w = render_to_string(&app, 39, 12);
    assert!(tiny_w.contains("Terminal too small"));
    assert!(tiny_w.contains("40x12"));

    let tiny_h = render_to_string(&app, 40, 11);
    assert!(tiny_h.contains("Terminal too small"));
}

#[test]
fn renders_help_and_tempo_entry_overlays_cleanly() {
    let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
    let mut app = App::new(controller, None);

    app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
    let help_screen = render_to_string(&app, 80, 24);
    assert!(help_screen.contains("Keyboard Controls"));
    assert!(help_screen.contains("Tap Tempo"));

    // Compact help at minimum 40x12 fits all controls and close hint without clipping.
    let compact_help = render_to_string(&app, 40, 12);
    assert!(compact_help.contains("Tap"));
    assert!(compact_help.contains("Mute"));
    assert!(compact_help.contains("Theme"));
    assert!(compact_help.contains("Quit"));
    assert!(compact_help.contains("Esc to close"));

    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::NONE));
    let picker_screen = render_to_string(&app, 80, 24);
    assert!(picker_screen.contains("Color Theme"));
    assert!(picker_screen.contains("gruvbox-dark"));
    assert!(picker_screen.contains("tokyonight"));
    assert!(picker_screen.contains("catppuccin-mocha"));
    assert!(picker_screen.contains("high-contrast"));

    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('9'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE));
    let input_screen = render_to_string(&app, 80, 24);
    assert!(input_screen.contains("Enter Tempo"));
    assert!(input_screen.contains("95█"));
}

#[test]
fn help_overlay_reflects_custom_keymap_overrides() {
    use crate::config::KeySpec;
    use crate::tui::app::TuiOptions;
    use crate::tui::keymap::Keymap;
    use std::collections::BTreeMap;

    let mut overrides = BTreeMap::new();
    overrides.insert(Action::TogglePlay, vec![KeySpec::parse("p").unwrap()]);
    overrides.insert(Action::ToggleHelp, vec![KeySpec::parse("H").unwrap()]);
    overrides.insert(Action::PaneRight, vec![KeySpec::parse("alt+l").unwrap()]);
    let keymap = Keymap::from_config(&overrides);
    let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
    let mut app = App::with_options(
        controller,
        TuiOptions {
            keymap,
            ..TuiOptions::default()
        },
    );

    app.handle_key(KeyEvent::new(KeyCode::Char('H'), KeyModifiers::NONE));
    let help_screen = render_to_string(&app, 80, 24);
    assert!(help_screen.contains("Press H or Esc to close"));
    assert!(help_screen.contains(" p "));
    assert!(help_screen.contains("A-l"));
}
