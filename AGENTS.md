# Takt — Agent Engineering Guide

`takt` is a single-crate Rust TUI and headless CLI metronome for solo practice, rehearsal, and live visual/audio timing (macOS & Linux first-class, Windows best-effort).

## Scope boundaries

- **In v1**: arbitrary & additive **Meters**, **Groupings**, explicit **Beat Units**, uniform base-unit **Subdivisions**, even-pair **Swing**, 4-tier **Accents** (Strong / Medium / Soft / Mute), rolling-average Tap Tempo, built-in DSP + custom WAV/FLAC/OGG **Sound Kits**, live Master / **Beat** / **Subdivision** mix balance, **Presets** and portable external YAML **Setlists**, **Rehearsal View** (`lazygit`-style numbered panes) & **Live View**, XDG `config.toml` with built-in/custom color themes and keymaps, headless CLI mode, and `--visual-only` fallback.
- **Mid-term future (do not build yet)**: practice trainers (tempo ramp, gap trainer, count-in/timer), multi-section tempo maps, session state persistence (`state.toml`).
- **Out of scope**: DAW/MIDI Clock/Ableton Link sync, multi-voice polyrhythms, embedded scripting or runtime plugin engines.

## Architecture & module boundaries

Keep `takt` a single Cargo crate with strict internal module seams:

- `src/domain/` — pure musical types (**Bar**, **Meter**, **Beat Unit**, **Tempo**, **Grouping**, **Subdivision**, **Swing**, **Accent**, **Preset**, **Setlist**), sample-accurate scheduler, Tap Tempo calculator. **Zero** audio (`cpal`), TUI (`ratatui`/`crossterm`), or filesystem I/O imports; deterministically unit-testable without hardware.
- `src/audio/` — `cpal` output stream, lock-free SPSC bridge (`rtrb`), real-time callback voice mixer, built-in DSP **Sound Kits**, off-thread `symphonia` sample decoder & resampler, device selection & disconnect recovery.
- `src/config/` — XDG paths (`$TAKT_CONFIG_DIR` / `~/.config/takt/`), `config.toml` (themes, keymaps, defaults, `setlist_dirs`), `presets.yaml`, standalone YAML **Setlists**.
- `src/tui/` — `ratatui` + `crossterm` event loop, ~60 FPS phase-synced visual metronome (proportional **Bar** timeline, continuous sweep + Braille pendulum, large **Tempo**/**Meter** readout), **Rehearsal View**, **Live View**, keymap dispatcher, theme palette.
- `src/cli.rs` & `src/main.rs` — `clap` CLI wiring TUI, `--headless`, and `--visual-only` modes.

## Non-negotiable engineering invariants

- **Real-time audio safety** (see `docs/adr/0001-audio-callback-clock.md`): the audio callback owns the master sample clock and must perform **zero heap allocations, zero locks/mutexes, and zero blocking I/O**. Use lock-free ring buffers/atomics across the thread boundary, a fixed-size pre-allocated polyphonic voice pool, master soft-clipping, and off-thread decoding/resampling for custom samples.
- **Mid-Bar edit semantics**: when stopped, all changes apply immediately. While playing, **Tempo**, volume/mute, **Sound Kit**, and individual **Accent** toggles apply immediately; **Meter**, **Grouping**, **Subdivision**, **Swing**, and **Preset** switches queue for the next **Bar** boundary (last-write-wins, surfaced as pending in the UI).
- **User file safety**: work out of the box with zero config files; never modify or overwrite hand-edited `config.toml`; never silently overwrite external YAML **Setlist** files (write only on explicit user Save).
- **Terminal & audio resilience**: always restore terminal raw mode and alternate screen on exit or panic; degrade layouts gracefully down to `40×12`; keep the app running with non-fatal status/reconnect on audio device disconnect, and fall back cleanly to a monotonic wall-clock in `--visual-only` or no-audio environments.
- **Domain vocabulary**: use canonical terms from `GLOSSARY.md` in types, CLI flags, UI labels, docs, and tests; never drift to avoided synonyms.

## Code quality, verification & commits

- Favor simplicity, clarity, and idiomatic Rust over speculative abstractions or unnecessary dependencies.
- Before considering any ticket done, run and pass:
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test`
- Write deterministic unit tests for `src/domain/` and `src/config/` that require neither an audio device nor a TTY.
- Use scoped, orthogonal commits (Conventional Commits, e.g. `feat(domain): ...`, `feat(audio): ...`, `fix(tui): ...`, `docs(adr): ...`) where each commit isolates one logical concern.

## Agent skills

### Issue tracker

Issues and specs are tracked in GitHub Issues (`GehriJan/takt`) via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five-label triage vocabulary (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.
