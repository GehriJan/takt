use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::paths::presets_file;
use crate::domain::{
    Bar, BeatUnit, Grouping, Meter, MixVolumes, Preset, Setlist, Subdivision, Swing, Tempo,
    format_accent_pattern, parse_accent_pattern,
};

/// Discovered standalone `.yaml` / `.yml` **Setlist** file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetlistFileInfo {
    pub path: PathBuf,
    pub display_name: String,
}

/// Errors returned while loading, validating, or saving **Presets** and **Setlists**.
#[derive(Debug, Error)]
pub enum PresetError {
    #[error("failed to read '{path}': {source}")]
    ReadFile {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write '{path}': {source}")]
    WriteFile {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid YAML in '{origin}' at {location}: {message}")]
    ParseYaml {
        origin: String,
        location: String,
        message: String,
    },

    #[error("invalid Preset entry #{index} ({label}) in '{origin}' ({field}): {detail}")]
    InvalidEntry {
        origin: String,
        index: usize,
        label: String,
        field: String,
        detail: String,
    },

    #[error(
        "unknown Preset reference '{name}' in '{origin}' (available global Presets: {available})"
    )]
    MissingPresetReference {
        origin: String,
        name: String,
        available: String,
    },

    #[error("Preset '{name}' not found (available global Presets: {available})")]
    PresetNotFound { name: String, available: String },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
enum SwingYaml {
    Number(f64),
    Text(String),
}

impl SwingYaml {
    fn parse(&self) -> Result<Swing, String> {
        match self {
            Self::Number(pct) => Swing::from_percent(*pct).map_err(|e| e.to_string()),
            Self::Text(raw) => raw.parse::<Swing>().map_err(|e| e.to_string()),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MixYaml {
    #[serde(skip_serializing_if = "Option::is_none")]
    master: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    beat: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subdivision: Option<f32>,
}

/// Shared YAML entry schema for both `~/.config/takt/presets.yaml` and external Setlist files.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PresetEntryYaml {
    /// Optional reference to a global Preset in `presets.yaml` (Setlists only).
    #[serde(skip_serializing_if = "Option::is_none")]
    preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tempo: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    meter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    beat_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grouping: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subdivision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    swing: Option<SwingYaml>,
    #[serde(skip_serializing_if = "Option::is_none")]
    accents: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mix: Option<MixYaml>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PresetsDocumentYaml {
    #[serde(default)]
    presets: Vec<PresetEntryYaml>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum GlobalPresetsFileYaml {
    Document(PresetsDocumentYaml),
    Sequence(Vec<PresetEntryYaml>),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SetlistDocumentYaml {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default)]
    presets: Vec<PresetEntryYaml>,
}

/// Loads global **Presets** from `<config_dir>/presets.yaml` if present.
///
/// Returns an empty list if no `presets.yaml` file exists; never creates or writes files.
pub fn load_global_presets(config_dir: Option<&Path>) -> Result<Vec<Preset>, PresetError> {
    let Some(dir) = config_dir else {
        return Ok(Vec::new());
    };
    let path = presets_file(dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let origin = path.display().to_string();
    let content = fs::read_to_string(&path).map_err(|source| PresetError::ReadFile {
        path: origin.clone(),
        source,
    })?;
    parse_global_presets_yaml(&content, &origin)
}

/// Parses global **Presets** YAML (`presets: [...]` or bare sequence).
pub fn parse_global_presets_yaml(content: &str, origin: &str) -> Result<Vec<Preset>, PresetError> {
    if content.trim().is_empty() {
        return Ok(Vec::new());
    }
    let raw: GlobalPresetsFileYaml =
        serde_yaml::from_str(content).map_err(|err| yaml_error(origin, err))?;
    let entries = match raw {
        GlobalPresetsFileYaml::Document(doc) => doc.presets,
        GlobalPresetsFileYaml::Sequence(seq) => seq,
    };

    let mut out = Vec::with_capacity(entries.len());
    for (idx, entry) in entries.into_iter().enumerate() {
        if entry.preset.is_some() {
            return Err(PresetError::InvalidEntry {
                origin: origin.to_owned(),
                index: idx + 1,
                label: entry.name.unwrap_or_else(|| "unnamed".to_owned()),
                field: "preset".to_owned(),
                detail: "global presets.yaml entries cannot reference another preset".to_owned(),
            });
        }
        out.push(resolve_entry(entry, idx + 1, origin, &[])?);
    }
    Ok(out)
}

/// Loads a standalone YAML **Setlist** file from anywhere on disk, resolving any
/// `preset:` references against `global_presets`.
///
/// Strictly read-only; never modifies the external YAML file.
pub fn load_setlist(path: &Path, global_presets: &[Preset]) -> Result<Setlist, PresetError> {
    let origin = path.display().to_string();
    let content = fs::read_to_string(path).map_err(|source| PresetError::ReadFile {
        path: origin.clone(),
        source,
    })?;
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Setlist");
    parse_setlist_yaml(&content, &origin, fallback_name, global_presets)
}

/// Parses standalone **Setlist** YAML with inline entries and/or global Preset references
/// plus optional inline field overrides.
pub fn parse_setlist_yaml(
    content: &str,
    origin: &str,
    default_name: &str,
    global_presets: &[Preset],
) -> Result<Setlist, PresetError> {
    if content.trim().is_empty() {
        return Ok(Setlist::new(default_name, Vec::new()));
    }
    let doc: SetlistDocumentYaml =
        serde_yaml::from_str(content).map_err(|err| yaml_error(origin, err))?;
    let name = doc
        .name
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_name.to_owned());

    let mut presets = Vec::with_capacity(doc.presets.len());
    for (idx, entry) in doc.presets.into_iter().enumerate() {
        presets.push(resolve_entry(entry, idx + 1, origin, global_presets)?);
    }
    Ok(Setlist::new(name, presets))
}

/// Looks up a global **Preset** by name (case-insensitive) or returns a clear error.
pub fn find_global_preset(presets: &[Preset], name: &str) -> Result<Preset, PresetError> {
    let query = name.trim();
    if let Some(found) = presets.iter().find(|p| p.name.eq_ignore_ascii_case(query)) {
        return Ok(found.clone());
    }
    Err(PresetError::PresetNotFound {
        name: query.to_owned(),
        available: format_available_presets(presets),
    })
}

/// Discovers `.yaml` and `.yml` **Setlist** files inside each configured directory.
///
/// Missing or unreadable directories are skipped silently so config stays portable.
pub fn discover_setlists(dirs: &[PathBuf]) -> Vec<SetlistFileInfo> {
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_yaml = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml")
                });
            if !is_yaml {
                continue;
            }
            let display_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("setlist")
                .to_owned();
            found.push(SetlistFileInfo { path, display_name });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    found
}

/// Explicitly writes a **Setlist** to `path` as clean YAML (called ONLY on user Save).
///
/// Entries that reference a global **Preset** (`base_preset`) preserve their `preset:`
/// reference and serialize only overridden fields when the referenced Preset exists in
/// `global_presets`.
pub fn save_setlist(
    path: &Path,
    setlist: &Setlist,
    global_presets: &[Preset],
) -> Result<(), PresetError> {
    let doc = SetlistDocumentYaml {
        name: Some(setlist.name.clone()),
        presets: setlist
            .presets
            .iter()
            .map(|p| preset_to_setlist_yaml(p, global_presets))
            .collect(),
    };
    let yaml = serde_yaml::to_string(&doc).map_err(|err| PresetError::InvalidEntry {
        origin: path.display().to_string(),
        index: 0,
        label: setlist.name.clone(),
        field: "serialize".to_owned(),
        detail: err.to_string(),
    })?;
    write_yaml_file(path, &yaml)
}

/// Explicitly writes global **Presets** to `<config_dir>/presets.yaml` (called ONLY on user Save).
pub fn save_global_presets(path: &Path, presets: &[Preset]) -> Result<(), PresetError> {
    let doc = PresetsDocumentYaml {
        presets: presets.iter().map(preset_to_yaml).collect(),
    };
    let yaml = serde_yaml::to_string(&doc).map_err(|err| PresetError::InvalidEntry {
        origin: path.display().to_string(),
        index: 0,
        label: "presets".to_owned(),
        field: "serialize".to_owned(),
        detail: err.to_string(),
    })?;
    write_yaml_file(path, &yaml)
}

fn write_yaml_file(path: &Path, content: &str) -> Result<(), PresetError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| PresetError::WriteFile {
            path: path.display().to_string(),
            source,
        })?;
    }
    fs::write(path, content).map_err(|source| PresetError::WriteFile {
        path: path.display().to_string(),
        source,
    })
}

fn round_tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn preset_to_setlist_yaml(preset: &Preset, global_presets: &[Preset]) -> PresetEntryYaml {
    let Some(ref_name) = preset.base_preset.as_deref() else {
        return preset_to_yaml(preset);
    };
    let Some(base) = global_presets
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case(ref_name))
    else {
        return preset_to_yaml(preset);
    };

    let name = if preset.name == base.name {
        None
    } else {
        Some(preset.name.clone())
    };
    let tempo = if (preset.tempo.bpm() - base.tempo.bpm()).abs() < 1e-9 {
        None
    } else {
        Some(preset.tempo.bpm())
    };
    let meter_changed = preset.bar.meter() != base.bar.meter();
    let meter = if meter_changed {
        Some(preset.bar.meter().to_string())
    } else {
        None
    };
    let base_bar_after_meter = base.bar.with_meter_preserving_feel(preset.bar.meter());
    let beat_unit = if preset.bar.beat_unit() != base_bar_after_meter.beat_unit() {
        Some(preset.bar.beat_unit().to_string())
    } else {
        None
    };
    let grouping = if preset.bar.grouping() != base_bar_after_meter.grouping() {
        Some(preset.bar.grouping().to_string())
    } else {
        None
    };
    let subdivision = if preset.bar.subdivision() != base_bar_after_meter.subdivision() {
        Some(preset.bar.subdivision().count())
    } else {
        None
    };
    let swing =
        if (preset.bar.swing().percent() - base_bar_after_meter.swing().percent()).abs() > 1e-6 {
            Some(SwingYaml::Number(round_tenth(preset.bar.swing().percent())))
        } else {
            None
        };
    let bar_after_grouping = if let Some(ref g_str) = grouping
        && let Ok(g) = g_str.parse::<Grouping>()
    {
        base_bar_after_meter
            .with_grouping(g)
            .unwrap_or(base_bar_after_meter)
    } else {
        base_bar_after_meter
    };
    let accents = if preset.bar.accents() != bar_after_grouping.accents() {
        Some(format_accent_pattern(preset.bar.accents()))
    } else {
        None
    };
    let kit = if preset.kit != base.kit {
        preset.kit.clone()
    } else {
        None
    };
    let mix = diff_mix_yaml(preset.mix, base.mix);

    PresetEntryYaml {
        preset: Some(base.name.clone()),
        name,
        tempo,
        meter,
        beat_unit,
        grouping,
        subdivision,
        swing,
        accents,
        kit,
        mix,
    }
}

fn diff_mix_yaml(current: MixVolumes, base: MixVolumes) -> Option<MixYaml> {
    let master = if (current.master - base.master).abs() > 1e-4 {
        Some((current.master * 100.0).round())
    } else {
        None
    };
    let beat = if (current.beat - base.beat).abs() > 1e-4 {
        Some((current.beat * 100.0).round())
    } else {
        None
    };
    let subdivision = if (current.subdivision - base.subdivision).abs() > 1e-4 {
        Some((current.subdivision * 100.0).round())
    } else {
        None
    };
    if master.is_none() && beat.is_none() && subdivision.is_none() {
        None
    } else {
        Some(MixYaml {
            master,
            beat,
            subdivision,
        })
    }
}

fn preset_to_yaml(preset: &Preset) -> PresetEntryYaml {
    let bar = &preset.bar;
    let grouping = if bar.grouping().is_simple() {
        None
    } else {
        Some(bar.grouping().to_string())
    };
    let subdivision = if bar.subdivision().count() == 1 {
        None
    } else {
        Some(bar.subdivision().count())
    };
    let swing = if bar.swing().is_straight() {
        None
    } else {
        Some(SwingYaml::Number(round_tenth(bar.swing().percent())))
    };
    let mix = if preset.mix == MixVolumes::default() {
        None
    } else {
        Some(MixYaml {
            master: Some((preset.mix.master * 100.0).round()),
            beat: Some((preset.mix.beat * 100.0).round()),
            subdivision: Some((preset.mix.subdivision * 100.0).round()),
        })
    };

    PresetEntryYaml {
        preset: None,
        name: Some(preset.name.clone()),
        tempo: Some(preset.tempo.bpm()),
        meter: Some(bar.meter().to_string()),
        beat_unit: Some(bar.beat_unit().to_string()),
        grouping,
        subdivision,
        swing,
        accents: Some(format_accent_pattern(bar.accents())),
        kit: preset.kit.clone(),
        mix,
    }
}

fn resolve_entry(
    entry: PresetEntryYaml,
    index: usize,
    origin: &str,
    global_presets: &[Preset],
) -> Result<Preset, PresetError> {
    let base = if let Some(ref_name) = entry.preset.as_deref() {
        let query = ref_name.trim();
        let found = global_presets
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(query))
            .ok_or_else(|| PresetError::MissingPresetReference {
                origin: origin.to_owned(),
                name: query.to_owned(),
                available: format_available_presets(global_presets),
            })?;
        Some(found.clone())
    } else {
        None
    };

    let name = match entry
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(explicit) => explicit.to_owned(),
        None => match &base {
            Some(b) => b.name.clone(),
            None => {
                return Err(PresetError::InvalidEntry {
                    origin: origin.to_owned(),
                    index,
                    label: "unnamed".to_owned(),
                    field: "name".to_owned(),
                    detail: "inline Preset entry requires a non-empty 'name'".to_owned(),
                });
            }
        },
    };

    let make_err = |field: &str, detail: String| PresetError::InvalidEntry {
        origin: origin.to_owned(),
        index,
        label: name.clone(),
        field: field.to_owned(),
        detail,
    };

    let tempo = match entry.tempo {
        Some(bpm) => Tempo::new(bpm).map_err(|e| make_err("tempo", e.to_string()))?,
        None => base.as_ref().map(|b| b.tempo).unwrap_or_default(),
    };

    // Build Bar starting from base (if referenced) or default 4/4.
    let mut bar = match (&base, entry.meter.as_deref()) {
        (Some(b), None) => b.bar,
        (Some(b), Some(meter_raw)) => {
            let meter: Meter = meter_raw
                .parse()
                .map_err(|e: crate::domain::DomainError| make_err("meter", e.to_string()))?;
            b.bar.with_meter_preserving_feel(meter)
        }
        (None, Some(meter_raw)) => {
            let meter: Meter = meter_raw
                .parse()
                .map_err(|e: crate::domain::DomainError| make_err("meter", e.to_string()))?;
            Bar::new(meter)
        }
        (None, None) => Bar::four_four(),
    };

    if let Some(unit_raw) = entry.beat_unit.as_deref() {
        let unit: BeatUnit = unit_raw
            .parse()
            .map_err(|e: crate::domain::DomainError| make_err("beat_unit", e.to_string()))?;
        bar = bar.with_beat_unit(unit);
    }
    if let Some(grouping_raw) = entry.grouping.as_deref() {
        let grouping: Grouping = grouping_raw
            .parse()
            .map_err(|e: crate::domain::DomainError| make_err("grouping", e.to_string()))?;
        bar = bar
            .with_grouping(grouping)
            .map_err(|e| make_err("grouping", e.to_string()))?;
    }
    if let Some(sub_n) = entry.subdivision {
        let sub = Subdivision::new(sub_n).map_err(|e| make_err("subdivision", e.to_string()))?;
        bar = bar.with_subdivision(sub);
    }
    if let Some(swing_raw) = &entry.swing {
        let swing = swing_raw.parse().map_err(|e| make_err("swing", e))?;
        bar = bar.with_swing(swing);
    }
    if let Some(accents_raw) = entry.accents.as_deref() {
        let accents =
            parse_accent_pattern(accents_raw).map_err(|e| make_err("accents", e.to_string()))?;
        bar = bar
            .with_accents(&accents)
            .map_err(|e| make_err("accents", e.to_string()))?;
    }

    let kit = entry
        .kit
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| base.as_ref().and_then(|b| b.kit.clone()));

    let mut mix = base.as_ref().map(|b| b.mix).unwrap_or_default();
    if let Some(m) = entry.mix {
        if let Some(pct) = m.master {
            mix.master = parse_mix_percent(pct).map_err(|e| make_err("mix.master", e))?;
        }
        if let Some(pct) = m.beat {
            mix.beat = parse_mix_percent(pct).map_err(|e| make_err("mix.beat", e))?;
        }
        if let Some(pct) = m.subdivision {
            mix.subdivision = parse_mix_percent(pct).map_err(|e| make_err("mix.subdivision", e))?;
        }
    }

    Ok(Preset {
        name,
        base_preset: base.map(|b| b.name),
        tempo,
        bar,
        kit,
        mix: mix.clamped(),
    })
}

fn parse_mix_percent(pct: f32) -> Result<f32, String> {
    if !pct.is_finite() || !(0.0..=200.0).contains(&pct) {
        return Err(format!(
            "mix percentage {pct} is out of range (expected 0 to 200)"
        ));
    }
    Ok(pct / 100.0)
}

fn yaml_error(origin: &str, err: serde_yaml::Error) -> PresetError {
    let location = err
        .location()
        .map(|loc| format!("line {}, column {}", loc.line(), loc.column()))
        .unwrap_or_else(|| "unknown position".to_owned());
    PresetError::ParseYaml {
        origin: origin.to_owned(),
        location,
        message: err.to_string(),
    }
}

fn format_available_presets(presets: &[Preset]) -> String {
    if presets.is_empty() {
        "none".to_owned()
    } else {
        presets
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Accent;

    #[test]
    fn parses_global_presets_in_both_document_and_sequence_forms() {
        let doc_yaml = r#"
presets:
  - name: "Jazz Swing"
    tempo: 132.5
    meter: "4/4"
    subdivision: 2
    swing: "66%"
    accents: "3121"
    kit: "woodblock"
    mix:
      master: 90
      subdivision: 60
"#;
        let presets = parse_global_presets_yaml(doc_yaml, "presets.yaml").unwrap();
        assert_eq!(presets.len(), 1);
        let p = &presets[0];
        assert_eq!(p.name, "Jazz Swing");
        assert_eq!(p.tempo.bpm(), 132.5);
        assert_eq!(p.bar.subdivision().count(), 2);
        assert_eq!(p.bar.effective_swing().to_string(), "66%");
        assert_eq!(
            p.bar.accents(),
            &[Accent::Strong, Accent::Soft, Accent::Medium, Accent::Soft]
        );
        assert_eq!(p.kit.as_deref(), Some("woodblock"));
        assert!((p.mix.master - 0.9).abs() < 1e-6);
        assert!((p.mix.beat - 1.0).abs() < 1e-6);
        assert!((p.mix.subdivision - 0.6).abs() < 1e-6);

        let seq_yaml = r#"
- name: "Simple"
  tempo: 100
"#;
        let seq = parse_global_presets_yaml(seq_yaml, "presets.yaml").unwrap();
        assert_eq!(seq.len(), 1);
        assert_eq!(seq[0].name, "Simple");
        assert_eq!(seq[0].bar, Bar::four_four());
    }

    #[test]
    fn setlist_merges_global_preset_references_with_inline_overrides() {
        let globals = parse_global_presets_yaml(
            r#"
presets:
  - name: "Jazz Swing"
    tempo: 132
    meter: "4/4"
    subdivision: 2
    swing: 66
    accents: "3121"
    kit: "woodblock"
    mix:
      master: 100
      beat: 95
      subdivision: 65
"#,
            "presets.yaml",
        )
        .unwrap();

        let setlist_yaml = r#"
name: "Friday Gig"
presets:
  - preset: "jazz swing"
    name: "Opener (Up-Tempo)"
    tempo: 148
    mix:
      subdivision: 50
  - name: "Balkan 7/8"
    tempo: 144
    meter: "7/8"
    grouping: "2+2+3"
    beat_unit: "eighth"
    kit: "percussion"
"#;
        let setlist = parse_setlist_yaml(setlist_yaml, "friday.yaml", "friday", &globals).unwrap();
        assert_eq!(setlist.name, "Friday Gig");
        assert_eq!(setlist.len(), 2);

        let opener = &setlist.presets[0];
        assert_eq!(opener.name, "Opener (Up-Tempo)");
        assert_eq!(opener.tempo.bpm(), 148.0);
        // Inherited from Jazz Swing:
        assert_eq!(opener.bar.subdivision().count(), 2);
        assert_eq!(opener.bar.effective_swing().to_string(), "66%");
        assert_eq!(opener.kit.as_deref(), Some("woodblock"));
        assert!((opener.mix.beat - 0.95).abs() < 1e-6);
        // Overridden inline:
        assert!((opener.mix.subdivision - 0.50).abs() < 1e-6);

        let balkan = &setlist.presets[1];
        assert_eq!(balkan.bar.meter().to_string(), "7/8");
        assert_eq!(balkan.bar.grouping().to_string(), "2+2+3");
        assert_eq!(balkan.bar.beat_unit(), BeatUnit::Eighth);
        assert_eq!(balkan.kit.as_deref(), Some("percussion"));
    }

    #[test]
    fn reports_clear_errors_for_invalid_yaml_missing_references_and_bad_fields() {
        let syntax = parse_setlist_yaml("presets:\n  - [unclosed", "gig.yaml", "gig", &[])
            .unwrap_err()
            .to_string();
        assert!(syntax.contains("gig.yaml"));
        assert!(syntax.contains("line"));

        let missing = parse_setlist_yaml(
            "presets:\n  - preset: \"Missing Groove\"\n",
            "gig.yaml",
            "gig",
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(missing.contains("Missing Groove"));
        assert!(missing.contains("gig.yaml"));

        let mismatch = parse_setlist_yaml(
            "presets:\n  - name: \"Bad\"\n    meter: \"7/8\"\n    grouping: \"3+3\"\n",
            "gig.yaml",
            "gig",
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(mismatch.contains("grouping"));
        assert!(mismatch.contains("Bad"));

        let bad_mix = parse_setlist_yaml(
            "presets:\n  - name: \"Loud\"\n    mix:\n      master: 300\n",
            "gig.yaml",
            "gig",
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(bad_mix.contains("mix.master"));
    }

    #[test]
    fn save_and_reload_setlist_and_discover_yaml_files() {
        let tmp = std::env::temp_dir().join("takt-test-setlists-roundtrip");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let bar = Bar::new("7/8".parse().unwrap())
            .with_grouping("2+2+3".parse().unwrap())
            .unwrap()
            .with_subdivision(Subdivision::new(2).unwrap())
            .with_swing(Swing::from_percent(62.5).unwrap());
        let mut p = Preset::new("Balkan", Tempo::new(136.5).unwrap(), bar);
        p.kit = Some("percussion".to_owned());
        p.mix = MixVolumes {
            master: 0.9,
            beat: 1.0,
            subdivision: 0.55,
        };

        let global_jazz = Preset::new(
            "Jazz Swing",
            Tempo::new(132.0).unwrap(),
            Bar::four_four()
                .with_subdivision(Subdivision::new(2).unwrap())
                .with_swing(Swing::from_percent(66.5).unwrap()),
        );
        let mut ref_entry = global_jazz.clone();
        ref_entry.base_preset = Some("Jazz Swing".to_owned());
        ref_entry.name = "Opener Swing".to_owned();
        ref_entry.tempo = Tempo::new(148.0).unwrap();

        let globals = vec![global_jazz];
        let setlist = Setlist::new("Tour Set", vec![ref_entry.clone(), p.clone()]);
        let path = tmp.join("tour.yaml");
        save_setlist(&path, &setlist, &globals).unwrap();
        fs::write(tmp.join("notes.txt"), "ignore me").unwrap();

        // Explicit save preserves `preset: Jazz Swing` reference and fractional swing!
        let saved_text = fs::read_to_string(&path).unwrap();
        assert!(saved_text.contains("preset: Jazz Swing"));
        assert!(saved_text.contains("62.5"));

        let discovered = discover_setlists(&[tmp.clone(), tmp.join("missing-dir")]);
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].display_name, "tour");

        let reloaded = load_setlist(&path, &globals).unwrap();
        assert_eq!(reloaded.name, "Tour Set");
        assert_eq!(reloaded.presets.len(), 2);
        assert_eq!(
            reloaded.presets[0].base_preset.as_deref(),
            Some("Jazz Swing")
        );
        assert_eq!(reloaded.presets[0].name, "Opener Swing");
        assert_eq!(reloaded.presets[0].tempo.bpm(), 148.0);
        assert!((reloaded.presets[0].bar.swing().percent() - 66.5).abs() < 1e-6);
        assert_eq!(reloaded.presets[1].name, p.name);
        assert_eq!(reloaded.presets[1].tempo, p.tempo);
        assert_eq!(reloaded.presets[1].bar, p.bar);
        assert_eq!(reloaded.presets[1].kit, p.kit);
        assert!((reloaded.presets[1].mix.subdivision - 0.55).abs() < 1e-3);

        let _ = fs::remove_dir_all(&tmp);
    }
}
