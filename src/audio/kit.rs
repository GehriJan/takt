use std::f64::consts::PI;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use thiserror::Error;

use crate::audio::dsp::{BuiltinKit, ClickTier};
use crate::config::kits_dir;

/// Maximum permitted duration for a single click sample (guards against accidental full songs).
const MAX_SAMPLE_DURATION_SECS: usize = 10;

/// Errors returned when discovering, parsing, or decoding a **Sound Kit**.
#[derive(Debug, Error)]
pub enum KitError {
    #[error("invalid sound kit name '{0}': kit names must not be empty or contain path separators")]
    InvalidName(String),

    #[error(
        "sound kit '{name}' not found (built-in kits: woodblock, mechanical, digital, percussion; custom kits live in {expected_path})"
    )]
    NotFound { name: String, expected_path: String },

    #[error("failed to read kit manifest '{path}': {source}")]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid kit manifest '{path}': {source}")]
    ParseManifest {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("kit manifest '{path}' has an empty sample path for '{slot}'")]
    EmptySlotPath { path: PathBuf, slot: &'static str },

    #[error("sound kit sample for '{slot}' not found at '{path}': {source}")]
    MissingSampleFile {
        slot: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(
        "failed to decode audio file '{path}' for '{slot}' (supported formats: WAV, FLAC, OGG): {reason}"
    )]
    DecodeSample {
        slot: &'static str,
        path: PathBuf,
        reason: String,
    },

    #[error("audio file '{path}' for '{slot}' contains no audio frames")]
    EmptySample { slot: &'static str, path: PathBuf },

    #[error(
        "audio file '{path}' for '{slot}' exceeds the {MAX_SAMPLE_DURATION_SECS}-second click sample limit"
    )]
    SampleTooLong { slot: &'static str, path: PathBuf },
}

/// Decoded, mono, output-sample-rate-matched audio buffers for a custom **Sound Kit**.
///
/// Immutable once constructed so it can be shared with the audio thread via `Arc`
/// with zero locks and zero real-time allocations.
#[derive(Debug)]
pub struct SampleKitData {
    pub id: String,
    pub display_name: String,
    pub sample_rate: u32,
    pub strong: Box<[f32]>,
    pub medium: Box<[f32]>,
    pub soft: Box<[f32]>,
    /// Optional dedicated Subdivision click; falls back to `soft` when absent.
    pub subdivision: Option<Box<[f32]>>,
}

impl SampleKitData {
    /// Returns the mono `f32` PCM buffer for the given [`ClickTier`].
    #[inline]
    pub fn samples_for(&self, tier: ClickTier) -> &[f32] {
        match tier {
            ClickTier::Strong => &self.strong,
            ClickTier::Medium => &self.medium,
            ClickTier::Soft => &self.soft,
            ClickTier::Subdivision => self.subdivision.as_deref().unwrap_or(&self.soft),
        }
    }

    /// Resamples all in-memory buffers to `target_sample_rate` off the audio thread.
    ///
    /// Used as a resilience fallback during audio reconnect if the original kit files on
    /// disk are no longer accessible.
    pub fn resampled(&self, target_sample_rate: u32) -> Self {
        let target = target_sample_rate.max(1);
        Self {
            id: self.id.clone(),
            display_name: self.display_name.clone(),
            sample_rate: target,
            strong: resample_mono(&self.strong, self.sample_rate, target).into_boxed_slice(),
            medium: resample_mono(&self.medium, self.sample_rate, target).into_boxed_slice(),
            soft: resample_mono(&self.soft, self.sample_rate, target).into_boxed_slice(),
            subdivision: self
                .subdivision
                .as_ref()
                .map(|buf| resample_mono(buf, self.sample_rate, target).into_boxed_slice()),
        }
    }
}

/// A ready-to-play **Sound Kit** (either a zero-asset built-in DSP kit or a decoded custom pack).
#[derive(Debug, Clone)]
pub enum SoundKit {
    Builtin(BuiltinKit),
    Custom(Arc<SampleKitData>),
}

impl SoundKit {
    /// Canonical kit identifier (e.g. `"woodblock"` or custom kit folder name).
    pub fn id(&self) -> &str {
        match self {
            Self::Builtin(kit) => kit.id(),
            Self::Custom(data) => &data.id,
        }
    }

    /// Human-readable display name.
    pub fn display_name(&self) -> &str {
        match self {
            Self::Builtin(kit) => kit.display_name(),
            Self::Custom(data) => &data.display_name,
        }
    }

    /// Returns the backing `Arc` if this is a custom sample kit.
    pub fn custom_data(&self) -> Option<&Arc<SampleKitData>> {
        match self {
            Self::Builtin(_) => None,
            Self::Custom(data) => Some(data),
        }
    }
}

impl Default for SoundKit {
    fn default() -> Self {
        Self::Builtin(BuiltinKit::default())
    }
}

/// Summary metadata for a discovered built-in or custom **Sound Kit**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitInfo {
    pub id: String,
    pub display_name: String,
    pub is_builtin: bool,
    pub manifest_path: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KitManifest {
    name: Option<String>,
    strong: String,
    medium: String,
    soft: String,
    subdivision: Option<String>,
}

/// Lists all built-in **Sound Kits** followed by any custom packs discovered under
/// `<config_dir>/kits/<name>/kit.toml`.
pub fn list_kits(config_dir: Option<&Path>) -> Vec<KitInfo> {
    let mut kits: Vec<KitInfo> = BuiltinKit::ALL
        .iter()
        .map(|&kit| KitInfo {
            id: kit.id().to_owned(),
            display_name: kit.display_name().to_owned(),
            is_builtin: true,
            manifest_path: None,
        })
        .collect();

    let Some(dir) = config_dir else {
        return kits;
    };
    let root = kits_dir(dir);
    let Ok(entries) = fs::read_dir(&root) else {
        return kits;
    };

    let mut custom = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(folder_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if folder_name.starts_with('.') || BuiltinKit::from_name(folder_name).is_some() {
            continue;
        }
        let manifest_path = path.join("kit.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let display_name = fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|raw| toml::from_str::<KitManifest>(&raw).ok())
            .and_then(|m| m.name)
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| folder_name.to_owned());

        custom.push(KitInfo {
            id: folder_name.to_owned(),
            display_name,
            is_builtin: false,
            manifest_path: Some(manifest_path),
        });
    }

    custom.sort_by(|a, b| a.id.cmp(&b.id));
    kits.extend(custom);
    kits
}

/// Loads a built-in or custom **Sound Kit** by name, decoding and resampling custom
/// audio files to `target_sample_rate` on the calling thread (never on the audio thread).
pub fn load_kit(
    name: &str,
    target_sample_rate: u32,
    config_dir: Option<&Path>,
) -> Result<SoundKit, KitError> {
    let trimmed = name.trim();
    if let Some(builtin) = BuiltinKit::from_name(trimmed) {
        return Ok(SoundKit::Builtin(builtin));
    }

    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(KitError::InvalidName(name.to_owned()));
    }

    let Some(dir) = config_dir else {
        return Err(KitError::NotFound {
            name: trimmed.to_owned(),
            expected_path: format!("<config_dir>/kits/{trimmed}/kit.toml"),
        });
    };

    let kits_root = kits_dir(dir);
    let (canonical_id, kit_dir) =
        resolve_custom_kit_dir(&kits_root, trimmed).ok_or_else(|| KitError::NotFound {
            name: trimmed.to_owned(),
            expected_path: kits_root
                .join(trimmed)
                .join("kit.toml")
                .display()
                .to_string(),
        })?;

    let data = load_custom_kit_from_dir(&canonical_id, &kit_dir, target_sample_rate)?;
    Ok(SoundKit::Custom(Arc::new(data)))
}

/// Resolves a custom kit directory under `kits_root`, matching case-insensitively and
/// returning the canonical on-disk folder name.
fn resolve_custom_kit_dir(kits_root: &Path, query: &str) -> Option<(String, PathBuf)> {
    let entries = fs::read_dir(kits_root).ok()?;
    let mut ci_match: Option<(String, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(folder_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if folder_name.starts_with('.') || !path.join("kit.toml").is_file() {
            continue;
        }
        if folder_name == query {
            return Some((folder_name.to_owned(), path));
        }
        if folder_name.eq_ignore_ascii_case(query)
            && ci_match
                .as_ref()
                .is_none_or(|(best, _)| folder_name < best.as_str())
        {
            ci_match = Some((folder_name.to_owned(), path));
        }
    }
    ci_match
}

/// Loads and decodes a custom **Sound Kit** directly from `kit_dir` (containing `kit.toml`).
pub fn load_custom_kit_from_dir(
    id: &str,
    kit_dir: &Path,
    target_sample_rate: u32,
) -> Result<SampleKitData, KitError> {
    let manifest_path = kit_dir.join("kit.toml");
    let raw = fs::read_to_string(&manifest_path).map_err(|source| KitError::ReadManifest {
        path: manifest_path.clone(),
        source,
    })?;
    let manifest: KitManifest = toml::from_str(&raw).map_err(|source| KitError::ParseManifest {
        path: manifest_path.clone(),
        source,
    })?;

    let display_name = manifest
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.to_owned());

    let loader = SlotLoader {
        kit_dir,
        manifest_path: &manifest_path,
        target_sample_rate: target_sample_rate.max(1),
    };
    let strong = loader.load("strong", &manifest.strong)?;
    let medium = loader.load("medium", &manifest.medium)?;
    let soft = loader.load("soft", &manifest.soft)?;
    let subdivision = manifest
        .subdivision
        .as_deref()
        .map(|path_str| loader.load("subdivision", path_str))
        .transpose()?;

    Ok(SampleKitData {
        id: id.to_owned(),
        display_name,
        sample_rate: loader.target_sample_rate,
        strong,
        medium,
        soft,
        subdivision,
    })
}

struct SlotLoader<'a> {
    kit_dir: &'a Path,
    manifest_path: &'a Path,
    target_sample_rate: u32,
}

impl SlotLoader<'_> {
    fn load(&self, slot: &'static str, raw_path: &str) -> Result<Box<[f32]>, KitError> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return Err(KitError::EmptySlotPath {
                path: self.manifest_path.to_path_buf(),
                slot,
            });
        }

        let sample_path = {
            let p = Path::new(trimmed);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                self.kit_dir.join(p)
            }
        };

        let (mono, src_rate) = decode_audio_file(&sample_path, slot)?;
        let resampled = resample_mono(&mono, src_rate, self.target_sample_rate);
        Ok(resampled.into_boxed_slice())
    }
}

/// Decodes a WAV, FLAC, or OGG file into mono `f32` PCM samples and returns `(samples, sample_rate)`.
fn decode_audio_file(path: &Path, slot: &'static str) -> Result<(Vec<f32>, u32), KitError> {
    let file = File::open(path).map_err(|source| KitError::MissingSampleFile {
        slot,
        path: path.to_path_buf(),
        source,
    })?;

    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|err| KitError::DecodeSample {
            slot,
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .or_else(|| {
            format
                .tracks()
                .iter()
                .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        })
        .ok_or_else(|| KitError::DecodeSample {
            slot,
            path: path.to_path_buf(),
            reason: "no supported audio track found".to_owned(),
        })?;

    let track_id = track.id;
    let mut sample_rate = track.codec_params.sample_rate.unwrap_or(0);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|err| KitError::DecodeSample {
            slot,
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;

    let mut mono = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => {
                return Err(KitError::DecodeSample {
                    slot,
                    path: path.to_path_buf(),
                    reason: err.to_string(),
                });
            }
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(err) => {
                return Err(KitError::DecodeSample {
                    slot,
                    path: path.to_path_buf(),
                    reason: err.to_string(),
                });
            }
        };

        let spec = *decoded.spec();
        if sample_rate == 0 {
            sample_rate = spec.rate;
        }
        let channels = spec.channels.count().max(1);
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }

        let max_frames = sample_rate.max(1) as usize * MAX_SAMPLE_DURATION_SECS;
        if mono.len() + frames > max_frames {
            return Err(KitError::SampleTooLong {
                slot,
                path: path.to_path_buf(),
            });
        }

        let buf = match &mut sample_buf {
            Some(buf) if buf.capacity() >= decoded.capacity() * channels => buf,
            _ => sample_buf.insert(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec)),
        };
        buf.copy_interleaved_ref(decoded);
        let interleaved = buf.samples();

        if channels == 1 {
            mono.extend(interleaved.iter().map(|&s| sanitize_sample(s)));
        } else {
            let inv_ch = 1.0 / channels as f64;
            for frame in interleaved.chunks_exact(channels) {
                let sum: f64 = frame.iter().map(|&s| f64::from(sanitize_sample(s))).sum();
                mono.push(sanitize_sample((sum * inv_ch) as f32));
            }
        }
    }

    if mono.is_empty() || sample_rate == 0 {
        return Err(KitError::EmptySample {
            slot,
            path: path.to_path_buf(),
        });
    }

    Ok((mono, sample_rate))
}

#[inline]
fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

/// Resamples mono `f32` audio from `src_rate` to `dst_rate` using band-limited Lanczos-3
/// windowed-sinc interpolation. Runs strictly off the audio thread.
pub fn resample_mono(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() || src_rate == dst_rate || src_rate == 0 || dst_rate == 0 {
        return input.iter().map(|&s| sanitize_sample(s)).collect();
    }

    let ratio = f64::from(dst_rate) / f64::from(src_rate);
    let out_len = ((input.len() as f64) * ratio).round().max(1.0) as usize;
    let step = f64::from(src_rate) / f64::from(dst_rate);

    // Anti-aliasing low-pass scaling when downsampling.
    let cutoff = ratio.min(1.0);
    let a = 3.0_f64;
    let support = (a / cutoff).min(24.0);
    let max_idx = (input.len() - 1) as isize;

    let mut output = Vec::with_capacity(out_len);
    for out_i in 0..out_len {
        let center = out_i as f64 * step;
        let start = (center - support).ceil() as isize;
        let end = (center + support).floor() as isize;

        let mut acc = 0.0_f64;
        let mut weight_sum = 0.0_f64;
        for idx in start..=end {
            let clamped = idx.clamp(0, max_idx) as usize;
            let dx = center - idx as f64;
            let x = dx * cutoff;
            let w = lanczos_kernel(x, a);
            acc += f64::from(sanitize_sample(input[clamped])) * w;
            weight_sum += w;
        }

        let sample = if weight_sum.abs() > 1e-12 {
            sanitize_sample((acc / weight_sum) as f32)
        } else {
            0.0
        };
        output.push(sample);
    }

    output
}

#[inline]
fn lanczos_kernel(x: f64, a: f64) -> f64 {
    let ax = x.abs();
    if ax < 1e-12 {
        1.0
    } else if ax >= a {
        0.0
    } else {
        let px = PI * ax;
        (px.sin() / px) * ((px / a).sin() / (px / a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "takt-kit-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Writes a minimal valid 16-bit PCM WAV file for deterministic offline tests.
    fn write_wav_16bit(path: &Path, sample_rate: u32, channels: u16, samples: &[i16]) {
        let data_bytes = (samples.len() * 2) as u32;
        let riff_size = 36 + data_bytes;
        let byte_rate = sample_rate * u32::from(channels) * 2;
        let block_align = channels * 2;

        let mut file = File::create(path).unwrap();
        file.write_all(b"RIFF").unwrap();
        file.write_all(&riff_size.to_le_bytes()).unwrap();
        file.write_all(b"WAVE").unwrap();
        file.write_all(b"fmt ").unwrap();
        file.write_all(&16u32.to_le_bytes()).unwrap();
        file.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        file.write_all(&channels.to_le_bytes()).unwrap();
        file.write_all(&sample_rate.to_le_bytes()).unwrap();
        file.write_all(&byte_rate.to_le_bytes()).unwrap();
        file.write_all(&block_align.to_le_bytes()).unwrap();
        file.write_all(&16u16.to_le_bytes()).unwrap();
        file.write_all(b"data").unwrap();
        file.write_all(&data_bytes.to_le_bytes()).unwrap();
        for &s in samples {
            file.write_all(&s.to_le_bytes()).unwrap();
        }
    }

    fn sine_i16(freq: f64, sample_rate: u32, frames: usize, amp: f64) -> Vec<i16> {
        (0..frames)
            .map(|i| {
                let s = (TAU * freq * i as f64 / f64::from(sample_rate)).sin() * amp;
                (s * f64::from(i16::MAX)).round() as i16
            })
            .collect()
    }

    #[test]
    fn resampler_preserves_sine_frequency_across_upsampling_and_downsampling() {
        let freq = 440.0;
        let src_rate = 44_100u32;
        let dst_rate = 48_000u32;
        let src: Vec<f32> = (0..4_410)
            .map(|i| (TAU * freq * i as f64 / f64::from(src_rate)).sin() as f32)
            .collect();

        let up = resample_mono(&src, src_rate, dst_rate);
        assert_eq!(up.len(), 4_800);

        // Compare interior (skipping tiny edge window) against analytical 440 Hz sine at 48 kHz.
        let mut sq_err = 0.0_f64;
        let count = 4_600;
        for (idx, &sample) in up.iter().enumerate().skip(100).take(count) {
            let expected = (TAU * freq * idx as f64 / f64::from(dst_rate)).sin();
            let d = f64::from(sample) - expected;
            sq_err += d * d;
        }
        let rms_err = (sq_err / count as f64).sqrt();
        assert!(rms_err < 1e-3, "upsampling RMS error too high: {rms_err}");

        // Downsample back from 48 kHz to 24 kHz.
        let down = resample_mono(&up, dst_rate, 24_000);
        assert_eq!(down.len(), 2_400);
        let peak = down.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(
            peak > 0.95,
            "downsampling attenuated 440 Hz too much: {peak}"
        );
    }

    #[test]
    fn custom_wav_kit_loads_downmixes_resamples_and_discovers_via_list_kits() {
        let cfg = unique_temp_dir("valid");
        let kit_dir = kits_dir(&cfg).join("studio-wood");
        fs::create_dir_all(&kit_dir).unwrap();

        // Write 44.1 kHz samples (strong is stereo to test mono downmix).
        let strong_mono = sine_i16(1000.0, 44_100, 441, 0.9);
        let strong_stereo: Vec<i16> = strong_mono.iter().flat_map(|&s| [s, s]).collect();
        write_wav_16bit(&kit_dir.join("strong.wav"), 44_100, 2, &strong_stereo);
        write_wav_16bit(
            &kit_dir.join("medium.wav"),
            44_100,
            1,
            &sine_i16(800.0, 44_100, 441, 0.7),
        );
        write_wav_16bit(
            &kit_dir.join("soft.wav"),
            44_100,
            1,
            &sine_i16(600.0, 44_100, 441, 0.5),
        );

        fs::write(
            kit_dir.join("kit.toml"),
            r#"
name = "Studio Wood"
strong = "strong.wav"
medium = "medium.wav"
soft = "soft.wav"
"#,
        )
        .unwrap();

        let listed = list_kits(Some(&cfg));
        assert_eq!(listed.len(), 5);
        assert_eq!(listed[4].id, "studio-wood");
        assert_eq!(listed[4].display_name, "Studio Wood");
        assert!(!listed[4].is_builtin);

        let loaded = load_kit("studio-wood", 48_000, Some(&cfg)).unwrap();
        assert_eq!(loaded.id(), "studio-wood");
        assert_eq!(loaded.display_name(), "Studio Wood");
        let data = loaded.custom_data().unwrap();
        assert_eq!(data.sample_rate, 48_000);
        // 441 frames at 44.1 kHz (10 ms) -> 480 frames at 48 kHz.
        assert_eq!(data.strong.len(), 480);
        assert_eq!(data.medium.len(), 480);
        assert_eq!(data.soft.len(), 480);
        // Omitted `subdivision` falls back to `soft`.
        assert_eq!(data.samples_for(ClickTier::Subdivision), &*data.soft);

        // Explicit `subdivision` sample overrides the fallback.
        write_wav_16bit(
            &kit_dir.join("sub.wav"),
            44_100,
            1,
            &sine_i16(1600.0, 44_100, 220, 0.35),
        );
        fs::write(
            kit_dir.join("kit.toml"),
            r#"
name = "Studio Wood"
strong = "strong.wav"
medium = "medium.wav"
soft = "soft.wav"
subdivision = "sub.wav"
"#,
        )
        .unwrap();
        let with_sub = load_kit("studio-wood", 48_000, Some(&cfg)).unwrap();
        let sub_data = with_sub.custom_data().unwrap();
        assert_eq!(sub_data.samples_for(ClickTier::Subdivision).len(), 239);
        assert_ne!(
            sub_data.samples_for(ClickTier::Subdivision),
            &*sub_data.soft
        );

        fs::remove_dir_all(&cfg).unwrap();
    }

    #[test]
    fn invalid_and_missing_custom_kits_return_actionable_errors() {
        let cfg = unique_temp_dir("errors");

        // 1. Unknown kit name
        let err = load_kit("nonexistent", 48_000, Some(&cfg)).unwrap_err();
        assert!(err.to_string().contains("not found"));
        assert!(err.to_string().contains("woodblock"));

        // 2. Path traversal rejected
        let err = load_kit("../escape", 48_000, Some(&cfg)).unwrap_err();
        assert!(err.to_string().contains("path separators"));

        // 3. Invalid TOML syntax
        let bad_toml_dir = kits_dir(&cfg).join("bad-toml");
        fs::create_dir_all(&bad_toml_dir).unwrap();
        fs::write(bad_toml_dir.join("kit.toml"), "strong = [broken").unwrap();
        let err = load_kit("bad-toml", 48_000, Some(&cfg)).unwrap_err();
        assert!(err.to_string().contains("invalid kit manifest"));

        // 4. Missing referenced WAV file
        let missing_wav_dir = kits_dir(&cfg).join("missing-wav");
        fs::create_dir_all(&missing_wav_dir).unwrap();
        fs::write(
            missing_wav_dir.join("kit.toml"),
            "strong = \"nope.wav\"\nmedium = \"m.wav\"\nsoft = \"s.wav\"\n",
        )
        .unwrap();
        let err = load_kit("missing-wav", 48_000, Some(&cfg)).unwrap_err();
        assert!(err.to_string().contains("not found"));
        assert!(err.to_string().contains("strong"));

        // 5. Corrupt audio bytes
        let corrupt_dir = kits_dir(&cfg).join("corrupt");
        fs::create_dir_all(&corrupt_dir).unwrap();
        fs::write(corrupt_dir.join("bad.wav"), b"not a real wav file").unwrap();
        fs::write(
            corrupt_dir.join("kit.toml"),
            "strong = \"bad.wav\"\nmedium = \"bad.wav\"\nsoft = \"bad.wav\"\n",
        )
        .unwrap();
        let err = load_kit("corrupt", 48_000, Some(&cfg)).unwrap_err();
        assert!(err.to_string().contains("failed to decode"));

        fs::remove_dir_all(&cfg).unwrap();
    }

    fn write_wav_f32(path: &Path, sample_rate: u32, channels: u16, samples: &[f32]) {
        let data_bytes = (samples.len() * 4) as u32;
        let riff_size = 36 + data_bytes;
        let byte_rate = sample_rate * u32::from(channels) * 4;
        let block_align = channels * 4;

        let mut out = Vec::with_capacity(44 + data_bytes as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float PCM
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for &s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        fs::write(path, out).unwrap();
    }

    /// Writes a minimal valid mono 16-bit FLAC file containing one verbatim frame.
    fn write_minimal_flac_16bit_mono(path: &Path, sample_rate: u32, samples: &[i16]) {
        fn crc8(data: &[u8]) -> u8 {
            let mut crc = 0u8;
            for &b in data {
                crc ^= b;
                for _ in 0..8 {
                    crc = if crc & 0x80 != 0 {
                        (crc << 1) ^ 0x07
                    } else {
                        crc << 1
                    };
                }
            }
            crc
        }

        fn crc16(data: &[u8]) -> u16 {
            let mut crc = 0u16;
            for &b in data {
                crc ^= u16::from(b) << 8;
                for _ in 0..8 {
                    crc = if crc & 0x8000 != 0 {
                        (crc << 1) ^ 0x8005
                    } else {
                        crc << 1
                    };
                }
            }
            crc
        }

        let block_size = samples.len() as u16;
        assert!(block_size >= 16);
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");

        // Last-metadata-block flag (0x80) | STREAMINFO (0), length = 34 bytes.
        out.push(0x80);
        out.extend_from_slice(&[0x00, 0x00, 0x22]);
        // min/max block size
        out.extend_from_slice(&block_size.to_be_bytes());
        out.extend_from_slice(&block_size.to_be_bytes());
        // min/max frame size (0 = unknown)
        out.extend_from_slice(&[0; 6]);
        // 20-bit sample_rate | 3-bit (channels - 1 = 0) | 5-bit (bps - 1 = 15) | 36-bit total_samples
        let sr_ch_bps_hi: u64 =
            (u64::from(sample_rate) << 44) | (15u64 << 36) | (samples.len() as u64);
        out.extend_from_slice(&sr_ch_bps_hi.to_be_bytes());
        // 16-byte MD5 (all zeros = unset)
        out.extend_from_slice(&[0; 16]);

        // Frame header (fixed blocksize, custom 16-bit blocksize, 48 kHz code 0b1010, mono, 16-bit)
        assert_eq!(sample_rate, 48_000);
        let frame_start = out.len();
        out.push(0xFF);
        out.push(0xF8); // sync + fixed blocksize
        out.push(0x7A); // blocksize: 16-bit at end of header (0b0111), sample_rate: 48 kHz (0b1010)
        out.push(0x08); // channel assignment: mono (0b0000), sample size: 16-bit (0b100), reserved 0
        out.push(0x00); // UTF-8 coded frame number 0
        out.extend_from_slice(&(block_size - 1).to_be_bytes());
        let hdr_crc = crc8(&out[frame_start..]);
        out.push(hdr_crc);

        // Subframe header: 0 padding | 0b000001 VERBATIM | 0 wasted bits = 0x02
        out.push(0x02);
        for &s in samples {
            out.extend_from_slice(&s.to_be_bytes());
        }
        let frame_crc = crc16(&out[frame_start..]);
        out.extend_from_slice(&frame_crc.to_be_bytes());
        fs::write(path, out).unwrap();
    }

    #[test]
    fn kit_manifest_rejects_unknown_keys() {
        let cfg = unique_temp_dir("unknown-key");
        let kit_dir = kits_dir(&cfg).join("typo-kit");
        fs::create_dir_all(&kit_dir).unwrap();
        let wav = sine_i16(1000.0, 48_000, 240, 0.7);
        write_wav_16bit(&kit_dir.join("c.wav"), 48_000, 1, &wav);
        fs::write(
            kit_dir.join("kit.toml"),
            "strong = \"c.wav\"\nmedium = \"c.wav\"\nsoft = \"c.wav\"\nsubdivison = \"c.wav\"\n",
        )
        .unwrap();

        let err = load_kit("typo-kit", 48_000, Some(&cfg)).unwrap_err();
        assert!(
            matches!(err, KitError::ParseManifest { .. }),
            "expected ParseManifest on typo key, got {err}"
        );
        fs::remove_dir_all(&cfg).unwrap();
    }

    #[test]
    fn float_wav_with_non_finite_samples_is_sanitized_to_zero() {
        let cfg = unique_temp_dir("nan-wav");
        let kit_dir = kits_dir(&cfg).join("nan-kit");
        fs::create_dir_all(&kit_dir).unwrap();
        let dirty = [
            0.5_f32,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -0.5,
            0.25,
        ];
        write_wav_f32(&kit_dir.join("dirty.wav"), 44_100, 1, &dirty);
        fs::write(
            kit_dir.join("kit.toml"),
            "strong = \"dirty.wav\"\nmedium = \"dirty.wav\"\nsoft = \"dirty.wav\"\n",
        )
        .unwrap();

        let loaded = load_kit("nan-kit", 48_000, Some(&cfg)).unwrap();
        let data = loaded.custom_data().unwrap();
        assert!(
            data.strong.iter().all(|s| s.is_finite()),
            "expected all decoded/resampled samples to be finite"
        );
        fs::remove_dir_all(&cfg).unwrap();
    }

    #[test]
    fn list_kits_skips_builtin_name_collisions_and_load_kit_resolves_case_insensitively() {
        let cfg = unique_temp_dir("casing");
        let colliding = kits_dir(&cfg).join("Woodblock");
        fs::create_dir_all(&colliding).unwrap();
        let wav = sine_i16(1000.0, 48_000, 240, 0.7);
        write_wav_16bit(&colliding.join("c.wav"), 48_000, 1, &wav);
        fs::write(
            colliding.join("kit.toml"),
            "strong = \"c.wav\"\nmedium = \"c.wav\"\nsoft = \"c.wav\"\n",
        )
        .unwrap();

        let custom = kits_dir(&cfg).join("Studio-Rim");
        fs::create_dir_all(&custom).unwrap();
        write_wav_16bit(&custom.join("c.wav"), 48_000, 1, &wav);
        fs::write(
            custom.join("kit.toml"),
            "strong = \"c.wav\"\nmedium = \"c.wav\"\nsoft = \"c.wav\"\n",
        )
        .unwrap();

        let listed = list_kits(Some(&cfg));
        assert_eq!(listed.len(), 5, "colliding built-in folder must be skipped");
        assert_eq!(listed[4].id, "Studio-Rim");

        let loaded = load_kit("studio-rim", 48_000, Some(&cfg)).unwrap();
        assert_eq!(loaded.id(), "Studio-Rim");
        fs::remove_dir_all(&cfg).unwrap();
    }

    #[test]
    fn custom_flac_kit_decodes_via_symphonia() {
        let cfg = unique_temp_dir("flac");
        let kit_dir = kits_dir(&cfg).join("flac-kit");
        fs::create_dir_all(&kit_dir).unwrap();
        let pcm = sine_i16(1000.0, 48_000, 256, 0.8);
        write_minimal_flac_16bit_mono(&kit_dir.join("click.flac"), 48_000, &pcm);
        fs::write(
            kit_dir.join("kit.toml"),
            "name = \"FLAC Click\"\nstrong = \"click.flac\"\nmedium = \"click.flac\"\nsoft = \"click.flac\"\n",
        )
        .unwrap();

        let loaded = load_kit("flac-kit", 48_000, Some(&cfg)).unwrap();
        let data = loaded.custom_data().unwrap();
        assert_eq!(data.strong.len(), 256);
        let peak = data.strong.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(
            peak > 0.75,
            "expected decoded FLAC sine peak > 0.75, got {peak}"
        );

        fs::remove_dir_all(&cfg).unwrap();
    }

    #[test]
    fn sample_kit_data_resampled_updates_rate_and_sanitizes_overshoot() {
        let data = SampleKitData {
            id: "mem".to_owned(),
            display_name: "In Memory".to_owned(),
            sample_rate: 44_100,
            strong: vec![0.5_f32; 441].into_boxed_slice(),
            medium: vec![0.3_f32; 441].into_boxed_slice(),
            soft: vec![0.2_f32; 441].into_boxed_slice(),
            subdivision: Some(vec![0.1_f32; 220].into_boxed_slice()),
        };
        let up = data.resampled(48_000);
        assert_eq!(up.sample_rate, 48_000);
        assert_eq!(up.strong.len(), 480);
        assert_eq!(up.medium.len(), 480);
        assert_eq!(up.soft.len(), 480);
        assert_eq!(up.subdivision.as_ref().unwrap().len(), 239);

        // Lanczos-3 overshoot on huge finite values must never produce +/-Infinity.
        let extreme = [
            -f32::MAX,
            f32::MAX,
            -f32::MAX,
            f32::MAX,
            -f32::MAX,
            f32::MAX,
        ];
        let resampled = resample_mono(&extreme, 44_100, 48_000);
        assert!(resampled.iter().all(|s| s.is_finite()));
    }
}
