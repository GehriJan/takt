# Takt

A terminal-based metronome for solo practice, rehearsal, and live visual/audio timing.

## Language

### Rhythm & Timing

**Bar**:
One complete rhythmic cycle defined by a **Meter**, optional **Grouping**, **Subdivision**, and per-pulse **Accent** pattern.
_Avoid_: Measure

**Meter**:
The time signature of a **Bar** (such as `4/4`, `6/8`, or `7/8`), expressing how many note-value units make up one cycle.
_Avoid_: Time sig

**Beat Unit**:
The note value (such as quarter note, dotted quarter, or eighth note) to which **Tempo** applies.
_Avoid_: Pulse unit

**Tempo**:
The playback speed in beats per minute (BPM), always measured in terms of a **Beat Unit**.
_Avoid_: Speed

**Beat**:
A primary rhythmic pulse within a **Bar**, determined by its **Meter** and **Grouping**.
_Avoid_: Click, tick

**Grouping**:
The partition of a **Bar** into compound or unequal **Beats** (such as `3+3` in `6/8` or `2+2+3` in `7/8`).

**Subdivision**:
The division of each **Beat** into finer pulses (such as eighth notes, triplets, or sixteenths).

**Swing**:
An asymmetric timing ratio applied to a **Subdivision** that delays offbeat pulses relative to on-beat pulses.

**Accent**:
The dynamic emphasis of a single **Beat** or **Subdivision** pulse: Strong, Medium, Soft, or Mute.
_Avoid_: Velocity, stress

### Sound & Organization

**Sound Kit**:
A named collection of click sounds mapping each audible **Accent** level (Strong, Medium, Soft) to a distinct synthesized voice or audio sample.
_Avoid_: Voice bank, patch

**Preset**:
A named, reusable metronome configuration capturing **Tempo**, **Beat Unit**, **Bar** structure, **Sound Kit**, and mix balance.
_Avoid_: Song, patch, pattern

**Setlist**:
An ordered sequence of **Presets** that a musician steps through during rehearsal or performance.
_Avoid_: Playlist, bank

### Views

**Rehearsal View**:
The multi-pane editing view pairing the visual metronome with numbered panels for **Bar** and **Accent** editing, **Presets** and **Setlists**, and **Sound Kit** mixing.
_Avoid_: Studio mode, edit mode

**Live View**:
The full-focus performance view dedicating the screen to the visual metronome and the current and upcoming **Presets** in the active **Setlist**.
_Avoid_: Stage mode, focus mode

