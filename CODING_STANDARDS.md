# Takt — Coding Standards

This document is read during **code review** (not mechanical linting). Deterministic checks live in `scripts/check.sh` (`cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `src/domain/` import purity, `GLOSSARY.md` avoided synonyms, and `clippy::too_many_arguments` bans). Everything below requires engineering judgement.

## 1. Real-Time Audio & Bar-Boundary Integrity

See `docs/adr/0001-audio-callback-clock.md`.

- **Zero allocations, zero deallocations, zero locks, zero blocking I/O on the audio callback thread.**
  - Decode and resample custom samples off-thread on the control thread; retain a reference to any `Arc<SampleKitData>` on the control thread so the audio callback never drops the final reference.
  - Keep command payloads passed over the SPSC ring buffer inline (no `Box` allocations freed on pop).
  - Use the fixed-size pre-allocated polyphonic voice pool and master soft-clipping.
- **Atomic Bar-boundary transitions (`Mid-Bar edit semantics`)**:
  - When stopped, every change applies immediately.
  - While playing, **Tempo**, volume/mute, **Sound Kit**, and individual **Accent** toggles apply immediately; **Meter**, **Grouping**, **Subdivision**, **Swing**, and **Preset** switches queue for the next **Bar** boundary (last-write-wins, surfaced as pending in the UI).
  - Every Bar-quantized parameter of a queued transition (including **Preset** **Sound Kit** and mix balance) must swap atomically inside `AudioProcessor` on the exact sample where `ScheduledPulse::applied_pending` fires — **never** deferred to the ~60 FPS TUI `tick()` loop after the downbeat.
  - A subsequent manual Rhythm edit while a **Preset** switch is pending must cancel the abandoned **Preset** cleanly (never carry over its **Tempo**, **Sound Kit**, or mix).

## 2. Single Source of Truth & End-to-End Wiring

- **No write-only config, CLI, or Theme fields**: every parsed `config.toml` option, CLI flag, Theme color role, and Keymap `Action` must have an observable runtime effect, appropriate CLI override precedence, and dynamic reflection in the `?` help overlay — backed by a test asserting the visible or behavioral effect.
- **No duplicated domain/config enums or value types across seams**: share canonical types (such as `MixVolumes` in `src/domain/` and `Action` in `src/config/keymap.rs`) rather than mirroring string tables or parallel structs across `config/`, `tui/`, and `audio/`.
- **Avoid Data Clumps**: when 3+ related parameters or fields travel together across functions or structs, bundle them into a focused domain or session type instead of widening signatures.

## 3. Clippy Suppressions & Idiomatic Simplicity

- Favor simplicity, clarity, and idiomatic Rust over speculative abstractions or unnecessary dependencies.
- Any `#[allow(clippy::...)]` attribute must be accompanied by an inline comment stating the concrete architectural invariant it protects (e.g., keeping `AudioCommand::ChangeBar` inline to avoid heap deallocation on the audio thread).

## 4. User File Safety & Authoring Preservation

- Work out of the box with zero config files present.
- **Never** create, modify, or overwrite hand-edited `config.toml`.
- **Never** silently write external YAML **Setlist** files; write to disk only on explicit user Save.
- When explicitly saving a **Setlist**, preserve user authoring structure: keep `preset: <name>` references with minimal override diffs against global `presets.yaml`, and preserve fractional `Swing` precision (tenths of a percent).
- Never let a single malformed YAML file in `setlist_dirs` block cycling to other valid **Setlists**; skip it and surface a non-fatal status notice.

## 5. Terminal & Audio Resilience

- **Terminal cleanup on every path**: raw mode and the alternate screen must always be restored on normal exit, panic, **and** partial initialization errors (e.g., if `terminal.clear()` fails after entering raw mode/alternate screen).
- **Graceful layout degradation down to `40×12`**: both **Rehearsal View** and **Live View** (including overlays like `?` help) must remain legible and unclipped at `40×12`; show the resize notice only below `40×12`.
- **Audio disconnect & no-audio fallback**: keep the app running with non-fatal status/reconnect on stream disconnect, and fall back cleanly to the monotonic wall-clock in `--visual-only` or hardware-less environments.

## 6. Domain Vocabulary (Judgement Calls)

See `GLOSSARY.md`. Beyond the avoided-synonym check in `scripts/check.sh`:

- Do not reuse canonical domain nouns (**Preset**, **Meter**, **Bar**, **Beat**, **Setlist**) as local variable names or labels for unrelated concepts (e.g., use `common_groupings` rather than `presets` for Grouping candidates, and `level_bar` rather than `meter` for a volume gauge).
- Respect context-sensitive terms (`click` is valid for an audio sound, `tick` for a TUI frame step, `accent_pattern` for an Accent string — never for a **Beat** or **Preset**).

## 7. Verification & Commits

- Unit tests in `src/domain/`, `src/config/`, and `src/tui/` must be deterministic and require neither an audio device nor a TTY.
- Use scoped, orthogonal Conventional Commits (`feat(domain): ...`, `fix(audio): ...`, `chore(ci): ...`) where each commit isolates one logical concern.
