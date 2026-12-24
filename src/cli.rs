use clap::Parser;

use crate::domain::{DomainError, Tempo};

/// Command-line options for `takt`.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "takt",
    version,
    about = "A professional terminal metronome for practice, rehearsal, and live timing"
)]
pub struct Cli {
    /// Tempo in beats per minute (20.0–400.0). Defaults to 120.0 BPM.
    #[arg(value_name = "BPM", value_parser = parse_tempo)]
    pub tempo: Option<Tempo>,

    /// Run without the interactive TUI (headless audio playback until Ctrl-C).
    #[arg(long)]
    pub headless: bool,
}

impl Cli {
    /// Returns the requested [`Tempo`], falling back to the default (120.0 BPM).
    pub fn resolved_tempo(&self) -> Tempo {
        self.tempo.unwrap_or_default()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_defaults_to_120_bpm() {
        let cli = Cli::try_parse_from(["takt", "--headless"]).unwrap();
        assert!(cli.headless);
        assert_eq!(cli.resolved_tempo().bpm(), 120.0);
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
}
