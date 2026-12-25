# Takt — Agent Engineering Guide

`takt` is a single-crate Rust TUI and headless CLI metronome for solo practice, rehearsal, and live visual/audio timing (macOS & Linux first-class, Windows best-effort).

## Module map

Keep `takt` a single Cargo crate with strict internal seams:

- `src/domain/` — pure musical types (**Bar**, **Meter**, **Beat Unit**, **Tempo**, **Grouping**, **Subdivision**, **Swing**, **Accent**, **Preset**, **Setlist**), sample-accurate scheduler, Tap Tempo, visual wall-clock. Zero audio, TUI, config, or filesystem I/O imports.
- `src/audio/` — `cpal` stream, lock-free SPSC ring buffer (`rtrb`), RT callback voice mixer, built-in DSP **Sound Kits**, off-thread `symphonia` sample decoder & resampler, disconnect recovery.
- `src/config/` — XDG paths (`$TAKT_CONFIG_DIR` / `~/.config/takt/`), read-only `config.toml` (themes, keymaps, defaults, `setlist_dirs`), `presets.yaml`, external YAML **Setlists**.
- `src/tui/` — `ratatui` + `crossterm` event loop, ~60 FPS phase-synced visual metronome, **Rehearsal View** (numbered panes `[1]`–`[4]`) & **Live View**, keymap dispatcher, theme palette:
  - `src/tui/app/` — `App` state & lifecycle (`mod.rs`), key/modal dispatch (`input.rs`), Rhythm/Accent edits (`rhythm.rs`), Setlist/Preset stepping & save (`setlist.rs`), Sound/Mix controls (`sound.rs`).
  - `src/tui/ui/` — top-level layout (`mod.rs`), **Rehearsal View** & metronome body (`rehearsal.rs`), numbered panes `[2]`–`[4]` (`panes.rs`), **Live View** (`live.rs`), headers & footer (`header.rs`), modals & help overlay (`modals.rs`).
- `src/cli.rs` & `src/main.rs` — `clap` CLI wiring TUI, `--headless`, and `--visual-only` modes.

## Scope guardrails

- **Mid-term future (do not build yet)**: practice trainers (tempo ramp, gap trainer, count-in/timer), multi-section tempo maps, session state persistence (`state.toml`).
- **Out of scope**: DAW/MIDI Clock/Ableton Link sync, multi-voice polyrhythms, embedded scripting or runtime plugin engines.

## Verification

Run the canonical guardrail before finishing any change (or enable `.githooks/pre-commit` via `git config core.hooksPath .githooks`):

```sh
./scripts/check.sh
```

## Key references

- **Coding standards (review-time rules & invariants)**: `CODING_STANDARDS.md`
- **Domain vocabulary (canonical terms & avoided synonyms)**: `GLOSSARY.md`
- **Architecture decisions**: `docs/adr/` (start with `docs/adr/0001-audio-callback-clock.md`)
- **Agent workflow docs**: `docs/agents/issue-tracker.md` (GitHub Issues `GehriJan/takt` via `gh`), `docs/agents/triage-labels.md`, `docs/agents/domain.md`
