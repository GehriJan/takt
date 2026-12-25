<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/banners/takt-banner-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/banners/takt-banner-light.svg">
    <img alt="takt — a professional terminal metronome" src="assets/brand/banners/takt-banner-light.svg" width="640">
  </picture>
</p>

<p align="center">
  <strong>A sample-accurate Rust TUI &amp; CLI metronome for solo practice, rehearsal, and live timing.</strong>
</p>

---

## Highlights

- **Sample-accurate audio engine**: lock-free audio callback clock (`cpal` + `rtrb`) with zero cumulative drift across thousands of bars, polyphonic voice mixing, and automatic device-disconnect recovery.
- **Expressive rhythm engine**: tempo from `20.0` to `400.0` BPM (tenth-BPM precision), arbitrary meters (`4/4`, `6/8`, `7/8`, …), additive beat groupings (`2+2+3`), configurable beat units (`1` to `32`, including dotted), subdivisions (`1`–`8`), swing (`50%`–`75%`), and 4-tier per-pulse accents (`Strong`, `Medium`, `Soft`, `Mute`).
- **Two TUI views**: **Rehearsal View** with numbered panes (`[1]`–`[4]`) for live rhythm, setlist, and mix editing, plus a distraction-free **Live View** (`--live` / `v`) built for stage visibility.
- **Phase-synced visuals**: ~60 FPS sweep bar and Braille pendulum arc synchronized directly to the audio clock, plus `--visual-only` mode when you don't want audio output.
- **Built-in DSP & custom Sound Kits**: `woodblock`, `mechanical`, `digital`, and `percussion` built in, or drop custom WAV/FLAC/OGG samples into `~/.config/takt/kits/`.
- **Presets & YAML Setlists**: queue bar, tempo, kit, and mix transitions cleanly on the next bar boundary without dropping a beat.
- **Headless CLI mode**: run `--headless` for scriptable or background audio playback until `Ctrl-C`.
- **Configurable themes & keymaps**: built-in `default`, `gruvbox-dark`, `tokyonight`, `catppuccin-mocha`, and `high-contrast` themes, plus custom palettes and key remapping via `config.toml`.

## Installation

Build and install from source with Cargo (Rust 2024 edition):

```sh
cargo install --path .
```

Or run directly during development:

```sh
cargo run -- 120 4/4
```

## Quick start

```sh
# 120 BPM in 4/4 (default)
takt

# 138 BPM in 7/8 with additive 2+2+3 grouping and mechanical kit
takt 138 7/8 --grouping 2+2+3 --kit mechanical

# Swung triplets in 4/4 with custom accent pattern (3=Strong, 2=Medium, 1=Soft, 0=Mute)
takt 96 4/4 --subdivision 2 --swing 66 --accents 3121

# Stage-ready Live View with a YAML setlist
takt --setlist gig.yaml --live

# Headless audio-only playback (Ctrl-C to stop)
takt 110 6/8 --headless

# Silent visual metronome (no audio device required)
takt 120 4/4 --visual-only

# Inspect available sound kits and audio output devices
takt --list-kits
takt --list-devices
```

Run `takt --help` for the full list of CLI flags.

## Default keybindings

| Key | Action |
|---|---|
| `Space` | Play / Stop |
| `m` | Mute / Unmute |
| `t` | Tap Tempo |
| `j` / `k` or `↓` / `↑` | Tempo `−1` / `+1` BPM |
| `J` / `K` or `Shift+↓` / `Shift+↑` | Tempo `−5` / `+5` BPM |
| `[` / `]` or `-` / `+` | Tempo fine-tune `−0.1` / `+0.1` BPM |
| `b` | Direct BPM entry |
| `1`–`4` / `Tab` / `Ctrl+h/j/k/l` | Focus panes (Metronome, Rhythm, Setlist, Sound) |
| `n` / `p` | Next / Previous Preset in Setlist |
| `Ctrl+s` | Save Setlist |
| `P` | Toggle Braille pendulum visualizer |
| `v` | Toggle Rehearsal View / Live View |
| `T` | Open Theme Picker |
| `?` | Toggle Help overlay |
| `q` / `Ctrl+c` | Quit |

## Configuration

`takt` reads configuration from `$TAKT_CONFIG_DIR` or `~/.config/takt/`:

- `config.toml` — default view, visualizer, kit, device, `setlist_dirs`, custom themes, and `[keymap]` overrides.
- `presets.yaml` — global named Presets.
- `kits/` — custom WAV/FLAC/OGG Sound Kits.

## Development

Run the full verification suite (formatting, domain purity, glossary check, clippy, unit tests, and PTY smoke tests):

```sh
./scripts/check.sh
```

See [AGENTS.md](AGENTS.md), [CODING_STANDARDS.md](CODING_STANDARDS.md), [GLOSSARY.md](GLOSSARY.md), and [docs/adr/](docs/adr/) for architecture notes.

## Brand assets

Logo masters, favicons, app icons, banners, and usage guidelines live in [assets/brand/](assets/brand/GUIDELINES.md).

## License

MIT
