use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use clap::Parser;

use takt::audio::AudioEngine;
use takt::cli::Cli;
use takt::domain::Bar;

fn main() -> ExitCode {
    let cli = Cli::parse();

    if !cli.headless {
        eprintln!("takt: interactive TUI is not yet implemented; try `takt --headless [BPM]`");
        return ExitCode::SUCCESS;
    }

    match run_headless(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("takt: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_headless(cli: Cli) -> Result<(), String> {
    let tempo = cli.resolved_tempo();
    let bar = cli.resolved_bar().map_err(|e| e.to_string())?;
    if !bar.swing().is_straight() && bar.effective_swing().is_straight() {
        eprintln!(
            "takt: swing {} ignored: it needs an even subdivision (2, 4, 6, or 8)",
            bar.swing()
        );
    }

    let mut engine = AudioEngine::open_default(tempo, bar).map_err(|e| e.to_string())?;

    let running = Arc::new(AtomicBool::new(true));
    let running_flag = Arc::clone(&running);
    let main_thread = thread::current();

    ctrlc::set_handler(move || {
        running_flag.store(false, Ordering::SeqCst);
        main_thread.unpark();
    })
    .map_err(|e| format!("failed to install Ctrl-C handler: {e}"))?;

    engine.start();
    eprintln!(
        "takt: {} BPM ({}) | {} | Woodblock (Ctrl-C to stop)",
        tempo,
        bar.beat_unit(),
        describe_bar(&bar),
    );

    while running.load(Ordering::SeqCst) {
        thread::park_timeout(Duration::from_millis(100));
    }

    engine.stop();
    Ok(())
}

fn describe_bar(bar: &Bar) -> String {
    let mut desc = bar.meter().to_string();
    if !bar.grouping().is_simple() {
        desc.push_str(&format!(" ({})", bar.grouping()));
    }
    if bar.subdivision().count() > 1 {
        desc.push_str(&format!(" ×{}", bar.subdivision()));
    }
    if !bar.effective_swing().is_straight() {
        desc.push_str(&format!(" swing {}", bar.effective_swing()));
    }
    desc
}
