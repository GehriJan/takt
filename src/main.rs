use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;

use takt::audio::{AudioEngine, AudioStatus, EngineConfig, list_kits, list_output_devices};
use takt::cli::Cli;
use takt::config::config_dir;
use takt::domain::Bar;
use takt::tui::backend::PlaybackController;
use takt::tui::run_tui;

const RECONNECT_INTERVAL: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.list_kits || cli.list_devices {
        return match run_listings(&cli) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("takt: {err}");
                ExitCode::FAILURE
            }
        };
    }

    let result = if cli.headless {
        run_headless(cli)
    } else {
        run_interactive(cli)
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("takt: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_interactive(cli: Cli) -> Result<(), String> {
    let tempo = cli.resolved_tempo();
    let bar = cli.resolved_bar().map_err(|e| e.to_string())?;
    let notice = if !bar.swing().is_straight() && bar.effective_swing().is_straight() {
        Some(format!(
            "Swing {} ignored (needs even subdivision)",
            bar.swing()
        ))
    } else {
        None
    };

    let cfg = EngineConfig {
        device_name: cli.device.clone(),
        kit_name: cli.resolved_kit_name().to_owned(),
        config_dir: config_dir(),
        tempo,
        bar,
        mix: cli.resolved_mix(),
    };
    let controller = PlaybackController::open(cfg, cli.visual_only).map_err(|e| e.to_string())?;
    run_tui(controller, notice).map_err(|e| format!("terminal error: {e}"))
}

fn run_listings(cli: &Cli) -> Result<(), String> {
    if cli.list_kits {
        let cfg_dir = config_dir();
        let kits = list_kits(cfg_dir.as_deref());
        for kit in kits {
            if kit.is_builtin {
                println!("{:<14} {} (built-in)", kit.id, kit.display_name);
            } else if let Some(path) = kit.manifest_path {
                println!("{:<14} {} ({})", kit.id, kit.display_name, path.display());
            } else {
                println!("{:<14} {}", kit.id, kit.display_name);
            }
        }
    }

    if cli.list_devices {
        if cli.list_kits {
            println!();
        }
        let devices = list_output_devices().map_err(|e| e.to_string())?;
        if devices.is_empty() {
            println!("No audio output devices found.");
        } else {
            for dev in devices {
                if dev.is_default {
                    println!("* {} (default)", dev.name);
                } else {
                    println!("  {}", dev.name);
                }
            }
        }
    }

    Ok(())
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

    let cfg = EngineConfig {
        device_name: cli.device.clone(),
        kit_name: cli.resolved_kit_name().to_owned(),
        config_dir: config_dir(),
        tempo,
        bar,
        mix: cli.resolved_mix(),
    };
    let mut engine = AudioEngine::open(cfg).map_err(|e| e.to_string())?;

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
        "takt: {} BPM ({}) | {} | {} | {} (Ctrl-C to stop)",
        tempo,
        bar.beat_unit(),
        describe_bar(&bar),
        engine.active_kit().display_name(),
        engine.active_device_name(),
    );

    let mut announced_disconnect = false;
    let mut last_reconnect_attempt = Instant::now() - RECONNECT_INTERVAL;

    while running.load(Ordering::SeqCst) {
        if engine.status() == AudioStatus::Disconnected {
            if !announced_disconnect {
                eprintln!("takt: audio output disconnected; attempting to reconnect...");
                announced_disconnect = true;
            }
            if last_reconnect_attempt.elapsed() >= RECONNECT_INTERVAL {
                last_reconnect_attempt = Instant::now();
                if engine.reconnect().is_ok() {
                    eprintln!("takt: reconnected to {}", engine.active_device_name());
                    announced_disconnect = false;
                }
            }
        }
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
