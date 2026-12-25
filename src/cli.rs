use std::path::PathBuf;

use clap::Parser;

use crate::audio::{BuiltinKit, MixVolumes};
use crate::config::{ViewMode, VisualizerStyle};
use crate::domain::{
    Accent, Bar, BeatUnit, DomainError, Grouping, Meter, Preset, Subdivision, Swing, Tempo,
    parse_accent_pattern,
};

/// Command-line options for `takt`.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "takt",
    version,
    about = "A professional terminal metronome for practice, rehearsal, and live timing"
)]
pub struct Cli {
    /// Tempo in beats per minute (20.0–400.0), counted in the Beat Unit. Defaults to 120.0.
    #[arg(value_name = "BPM", value_parser = parse_tempo)]
    pub tempo: Option<Tempo>,

    /// Meter such as 4/4, 6/8, or 7/8. Defaults to 4/4.
    #[arg(value_name = "METER", value_parser = parse_domain::<Meter>)]
    pub meter: Option<Meter>,

    /// Grouping of the Bar's pulses into Beats, such as 2+2+3 for 7/8.
    #[arg(long, value_name = "BEATS", value_parser = parse_domain::<Grouping>)]
    pub grouping: Option<Grouping>,

    /// Note value the tempo counts: whole, half, dotted-half, quarter, dotted-quarter,
    /// eighth, dotted-eighth, sixteenth (or 1, 2, 2., 4, 4., 8, 8., 16).
    /// Defaults to the Meter's natural Beat Unit (quarter in 4/4, dotted-quarter in 6/8).
    #[arg(long, value_name = "UNIT", value_parser = parse_domain::<BeatUnit>)]
    pub beat_unit: Option<BeatUnit>,

    /// Pulses per base unit of the Meter: 1 (none) to 8, e.g. 2 for duplets, 3 for triplets.
    #[arg(long, value_name = "N", value_parser = parse_domain::<Subdivision>)]
    pub subdivision: Option<Subdivision>,

    /// Swing for even Subdivisions as a percentage from 50 (straight) to 75, e.g. 66.
    #[arg(long, value_name = "PERCENT", value_parser = parse_domain::<Swing>)]
    pub swing: Option<Swing>,

    /// Accent per pulse, one digit each: 3 Strong, 2 Medium, 1 Soft, 0 Mute (e.g. 3121).
    #[arg(long, value_name = "PATTERN", value_parser = parse_accents)]
    pub accents: Option<AccentPattern>,

    /// Sound Kit to play (built-in: woodblock, mechanical, digital, percussion; or a custom kit).
    #[arg(long, value_name = "NAME")]
    pub kit: Option<String>,

    /// List all available built-in and custom Sound Kits and exit.
    #[arg(long)]
    pub list_kits: bool,

    /// Audio output device name (or unique substring). Defaults to the OS default output device.
    #[arg(long, value_name = "NAME")]
    pub device: Option<String>,

    /// List available audio output devices and exit.
    #[arg(long)]
    pub list_devices: bool,

    /// Master output volume percentage (0–200). Defaults to 100.
    #[arg(long, value_name = "PERCENT", value_parser = parse_volume)]
    pub volume: Option<f32>,

    /// Beat volume percentage (0–200). Defaults to 100.
    #[arg(long, value_name = "PERCENT", value_parser = parse_volume)]
    pub beat_volume: Option<f32>,

    /// Subdivision volume percentage (0–200). Defaults to 100.
    #[arg(long, value_name = "PERCENT", value_parser = parse_volume)]
    pub subdivision_volume: Option<f32>,

    /// Color theme name (built-in: default, gruvbox-dark, tokyonight, catppuccin-mocha,
    /// high-contrast; or a custom theme from config.toml).
    #[arg(long, value_name = "NAME")]
    pub theme: Option<String>,

    /// Visual metronome style: pendulum (sweep + Braille pendulum arc) or sweep (sweep only).
    #[arg(long, value_name = "STYLE", value_parser = parse_visualizer)]
    pub visualizer: Option<VisualizerStyle>,

    /// Standalone YAML Setlist file to load from anywhere on disk.
    #[arg(long, value_name = "PATH")]
    pub setlist: Option<PathBuf>,

    /// Named Preset to load from the active Setlist or ~/.config/takt/presets.yaml.
    #[arg(long, value_name = "NAME")]
    pub preset: Option<String>,

    /// Open directly in distraction-free Live View (overrides default_view in config.toml).
    #[arg(long, conflicts_with = "headless")]
    pub live: bool,

    /// Run without the interactive TUI (headless audio playback until Ctrl-C).
    #[arg(long)]
    pub headless: bool,

    /// Run the interactive TUI with a monotonic visual clock and no audio output.
    #[arg(long, conflicts_with = "headless")]
    pub visual_only: bool,
}

impl Cli {
    /// Returns the requested [`Tempo`], falling back to `preset` and then `120.0` BPM.
    pub fn resolved_tempo(&self) -> Tempo {
        self.resolved_tempo_with_preset(None)
    }

    pub fn resolved_tempo_with_preset(&self, preset: Option<&Preset>) -> Tempo {
        self.tempo
            .or_else(|| preset.map(|p| p.tempo))
            .unwrap_or_default()
    }

    /// Returns the requested Sound Kit name: CLI > Preset > `config_default` > `woodblock`.
    pub fn resolved_kit_name<'a>(
        &'a self,
        preset: Option<&'a Preset>,
        config_default: Option<&'a str>,
    ) -> &'a str {
        self.kit
            .as_deref()
            .or_else(|| preset.and_then(|p| p.kit.as_deref()))
            .or(config_default)
            .unwrap_or(BuiltinKit::Woodblock.id())
    }

    /// Returns the requested audio output device, falling back to `config_default`.
    pub fn resolved_device<'a>(&'a self, config_default: Option<&'a str>) -> Option<String> {
        self.device.as_deref().or(config_default).map(str::to_owned)
    }

    /// Returns the requested [`VisualizerStyle`], falling back to `config_default`.
    pub fn resolved_visualizer(&self, config_default: VisualizerStyle) -> VisualizerStyle {
        self.visualizer.unwrap_or(config_default)
    }

    /// Returns the startup [`ViewMode`], giving `--live` precedence over `config_default`.
    pub fn resolved_view(&self, config_default: ViewMode) -> ViewMode {
        if self.live {
            ViewMode::Live
        } else {
            config_default
        }
    }

    /// Returns the resolved Master / Beat / Subdivision mix gains.
    pub fn resolved_mix(&self) -> MixVolumes {
        self.resolved_mix_with_preset(None)
    }

    pub fn resolved_mix_with_preset(&self, preset: Option<&Preset>) -> MixVolumes {
        let base = preset.map(|p| p.mix).unwrap_or_default();
        MixVolumes {
            master: self.volume.unwrap_or(base.master),
            beat: self.beat_volume.unwrap_or(base.beat),
            subdivision: self.subdivision_volume.unwrap_or(base.subdivision),
        }
        .clamped()
    }

    /// Builds the [`Bar`] described by the rhythm options (layering CLI flags over `preset`).
    pub fn resolved_bar(&self) -> Result<Bar, DomainError> {
        self.resolved_bar_with_preset(None)
    }

    pub fn resolved_bar_with_preset(&self, preset: Option<&Preset>) -> Result<Bar, DomainError> {
        let mut bar = match (preset, self.meter) {
            (Some(p), None) => p.bar,
            (Some(p), Some(meter)) => {
                if meter == p.bar.meter() {
                    p.bar
                } else {
                    Bar::new(meter)
                        .with_subdivision(p.bar.subdivision())
                        .with_swing(p.bar.swing())
                }
            }
            (None, Some(meter)) => Bar::new(meter),
            (None, None) => Bar::four_four(),
        };
        if let Some(beat_unit) = self.beat_unit {
            bar = bar.with_beat_unit(beat_unit);
        }
        if let Some(grouping) = self.grouping {
            bar = bar.with_grouping(grouping)?;
        }
        if let Some(subdivision) = self.subdivision {
            bar = bar.with_subdivision(subdivision);
        }
        if let Some(swing) = self.swing {
            bar = bar.with_swing(swing);
        }
        if let Some(accents) = &self.accents {
            bar = bar.with_accents(&accents.0)?;
        }
        Ok(bar)
    }
}

fn parse_tempo(raw: &str) -> Result<Tempo, String> {
    let bpm: f64 = raw.parse().map_err(|_| {
        format!(
            "invalid tempo '{raw}': expected a number between {} and {}",
            Tempo::MIN_BPM,
            Tempo::MAX_BPM
        )
    })?;
    Tempo::new(bpm).map_err(|err: DomainError| err.to_string())
}

fn parse_domain<T>(raw: &str) -> Result<T, String>
where
    T: std::str::FromStr<Err = DomainError>,
{
    raw.parse().map_err(|err: DomainError| err.to_string())
}

fn parse_visualizer(raw: &str) -> Result<VisualizerStyle, String> {
    raw.parse()
}

fn parse_volume(raw: &str) -> Result<f32, String> {
    let number = raw.trim().trim_end_matches('%').trim();
    let pct: f32 = number
        .parse()
        .map_err(|_| format!("invalid volume '{raw}': expected a percentage between 0 and 200"))?;
    if !pct.is_finite() || !(0.0..=200.0).contains(&pct) {
        return Err(format!(
            "volume '{raw}' is out of range (expected 0 to 200%)"
        ));
    }
    Ok(pct / 100.0)
}

/// Parsed `--accents` pattern wrapper so `clap` treats it as a single argument value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccentPattern(pub Vec<Accent>);

fn parse_accents(raw: &str) -> Result<AccentPattern, String> {
    parse_accent_pattern(raw)
        .map(AccentPattern)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_defaults_to_120_bpm_in_four_four() {
        let cli = Cli::try_parse_from(["takt", "--headless"]).unwrap();
        assert!(cli.headless);
        assert_eq!(cli.resolved_tempo().bpm(), 120.0);
        assert_eq!(cli.resolved_bar().unwrap(), Bar::four_four());
        assert_eq!(cli.resolved_kit_name(None, None), "woodblock");
        assert_eq!(cli.resolved_kit_name(None, Some("digital")), "digital");
        assert_eq!(
            cli.resolved_device(Some("USB Audio")).as_deref(),
            Some("USB Audio")
        );
        assert_eq!(cli.resolved_mix(), MixVolumes::default());
        assert_eq!(cli.resolved_view(ViewMode::Rehearsal), ViewMode::Rehearsal);
        assert_eq!(cli.resolved_view(ViewMode::Live), ViewMode::Live);
    }

    #[test]
    fn cli_accepts_positional_tempo_in_either_order() {
        let a = Cli::try_parse_from(["takt", "--headless", "140"]).unwrap();
        assert_eq!(a.resolved_tempo().bpm(), 140.0);

        let b = Cli::try_parse_from(["takt", "92.5", "--headless"]).unwrap();
        assert_eq!(b.resolved_tempo().bpm(), 92.5);
    }

    #[test]
    fn cli_rejects_out_of_range_tempo_with_clear_message() {
        let low = Cli::try_parse_from(["takt", "--headless", "10"]).unwrap_err();
        assert!(low.to_string().contains("out of range"));

        let high = Cli::try_parse_from(["takt", "--headless", "450"]).unwrap_err();
        assert!(high.to_string().contains("out of range"));
    }

    #[test]
    fn cli_builds_additive_bar_with_subdivision_and_swing() {
        let cli = Cli::try_parse_from([
            "takt",
            "--headless",
            "120",
            "7/8",
            "--grouping",
            "2+2+3",
            "--subdivision",
            "2",
            "--swing",
            "60%",
        ])
        .unwrap();
        let bar = cli.resolved_bar().unwrap();
        assert_eq!(bar.meter().to_string(), "7/8");
        assert_eq!(bar.beat_unit(), BeatUnit::Eighth);
        assert_eq!(bar.grouping().to_string(), "2+2+3");
        assert_eq!(bar.subdivision().count(), 2);
        assert_eq!(bar.effective_swing().ratio(), 0.6);
    }

    #[test]
    fn cli_overrides_beat_unit_and_accents() {
        let cli = Cli::try_parse_from([
            "takt",
            "90",
            "6/8",
            "--beat-unit",
            "eighth",
            "--accents",
            "302010",
        ])
        .unwrap();
        let bar = cli.resolved_bar().unwrap();
        assert_eq!(bar.beat_unit(), BeatUnit::Eighth);
        use Accent::{Medium as M, Mute as Z, Soft as S, Strong as X};
        assert_eq!(bar.accents(), &[X, Z, M, Z, S, Z]);
    }

    #[test]
    fn cli_parses_kit_device_listing_and_mix_volumes() {
        let cli = Cli::try_parse_from([
            "takt",
            "--headless",
            "--kit",
            "percussion",
            "--device",
            "Built-in",
            "--volume",
            "80%",
            "--beat-volume",
            "100",
            "--subdivision-volume",
            "50%",
        ])
        .unwrap();
        assert_eq!(cli.resolved_kit_name(None, Some("digital")), "percussion");
        assert_eq!(
            cli.resolved_device(Some("Other")).as_deref(),
            Some("Built-in")
        );
        let mix = cli.resolved_mix();
        assert!((mix.master - 0.8).abs() < 1e-6);
        assert!((mix.beat - 1.0).abs() < 1e-6);
        assert!((mix.subdivision - 0.5).abs() < 1e-6);

        let list = Cli::try_parse_from(["takt", "--list-kits", "--list-devices"]).unwrap();
        assert!(list.list_kits);
        assert!(list.list_devices);

        let bad_vol = Cli::try_parse_from(["takt", "--volume", "250"]).unwrap_err();
        assert!(bad_vol.to_string().contains("out of range"));

        let visual = Cli::try_parse_from([
            "takt",
            "--visual-only",
            "--theme",
            "gruvbox-dark",
            "--visualizer",
            "sweep",
            "110",
            "3/4",
        ])
        .unwrap();
        assert!(visual.visual_only);
        assert!(!visual.headless);
        assert_eq!(visual.theme.as_deref(), Some("gruvbox-dark"));
        assert_eq!(
            visual.resolved_visualizer(VisualizerStyle::Pendulum),
            VisualizerStyle::Sweep
        );
        assert_eq!(visual.resolved_tempo().bpm(), 110.0);

        assert!(Cli::try_parse_from(["takt", "--visualizer", "oscilloscope"]).is_err());
        assert!(Cli::try_parse_from(["takt", "--headless", "--visual-only"]).is_err());
    }

    #[test]
    fn cli_reports_rhythm_errors_clearly() {
        let mismatch = Cli::try_parse_from(["takt", "120", "7/8", "--grouping", "3+3"]).unwrap();
        assert!(
            mismatch
                .resolved_bar()
                .unwrap_err()
                .to_string()
                .contains("spans 6 pulses")
        );

        let bad = Cli::try_parse_from(["takt", "120", "4/4", "--accents", "31x1"]).unwrap_err();
        assert!(bad.to_string().contains("invalid accent pattern"));

        let bad_meter = Cli::try_parse_from(["takt", "120", "4/3"]).unwrap_err();
        assert!(bad_meter.to_string().contains("invalid meter"));
    }

    #[test]
    fn cli_parses_setlist_preset_and_live_flags_with_override_precedence() {
        let cli = Cli::try_parse_from([
            "takt",
            "--setlist",
            "/tmp/friday.yaml",
            "--preset",
            "Opener",
            "--live",
            "150",
        ])
        .unwrap();
        assert_eq!(cli.setlist, Some(PathBuf::from("/tmp/friday.yaml")));
        assert_eq!(cli.preset.as_deref(), Some("Opener"));
        assert!(cli.live);
        assert_eq!(cli.resolved_view(ViewMode::Rehearsal), ViewMode::Live);

        let mut base = Preset::new(
            "Opener",
            Tempo::new(120.0).unwrap(),
            Bar::new("7/8".parse().unwrap()),
        );
        base.kit = Some("percussion".to_owned());
        assert_eq!(cli.resolved_tempo_with_preset(Some(&base)).bpm(), 150.0);
        assert_eq!(
            cli.resolved_bar_with_preset(Some(&base))
                .unwrap()
                .meter()
                .to_string(),
            "7/8"
        );
        assert_eq!(
            cli.resolved_kit_name(Some(&base), Some("digital")),
            "percussion"
        );

        assert!(Cli::try_parse_from(["takt", "--headless", "--live"]).is_err());
    }
}
