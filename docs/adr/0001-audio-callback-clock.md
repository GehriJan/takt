# Audio-callback master clock

A metronome's primary job is rock-solid rhythmic stability; even a few milliseconds of OS scheduling jitter are audible to musicians. We drive rhythm timing directly from a monotonic sample counter inside the real-time audio device callback (`cpal`), rendering synthesized clicks and pre-decoded samples with zero heap allocations and zero locks on the audio thread. The TUI and CLI communicate with the audio thread exclusively via lock-free ring buffers and atomics, reading exact bar/beat phase snapshots for ~60 FPS visual sync.

## Considered Options

- **OS timer thread + one-shot playback (`rodio` / `std::thread::sleep`)**: Much simpler to wire up, but subject to OS scheduler wake-up jitter, timer drift against the audio hardware clock, and non-deterministic latency when triggering sounds.

## Consequences

- All custom audio samples must be decoded and resampled to the output device's sample rate off the audio thread before being swapped in atomically.
- Active click polyphony uses a fixed-size pre-allocated voice pool on the audio thread.
- When running in `--visual-only` mode or when no audio output device is available, a monotonic wall-clock driver feeds the same scheduler interface so the visual metronome remains usable.
