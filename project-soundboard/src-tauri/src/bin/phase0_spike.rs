//! Phase 0 — Technical Feasibility Spike CLI (blueprint §13).
//!
//! Membuktikan jalur audio real-time sebelum membangun UI besar:
//!   Mic (WASAPI Shared) -> SPSC Ring Buffer -> Spike DSP (smooth gain/tone/mute)
//!   -> ASRC (rubato + PID clock drift) -> Virtual Cable & Monitor Output
//!
//! Contoh penggunaan:
//!   cargo run --bin phase0_spike -- --list
//!   cargo run --bin phase0_spike -- --input default --output "CABLE Input" --buffer 256 --duration 60

use std::{env, thread, time::Duration};

use project_soundboard_lib::audio::{
    devices::{list_input_devices, list_output_devices},
    engine::{AudioEngine, EngineCommand, SpikeConfig},
    LATENCY_TARGET_MS,
};

fn print_usage() {
    println!("Project Soundboard — Phase 0 Audio Spike");
    println!("Opsi:");
    println!("  --list                     Daftar perangkat input/output audio");
    println!("  --input <nama|default>     Perangkat input mic (default: default)");
    println!("  --output <nama|default>    Perangkat output/virtual cable (default: default)");
    println!("  --monitor <nama>           Perangkat monitor headphone opsional");
    println!("  --buffer <128|256|480>     Ukuran buffer frame (default: 256)");
    println!("  --duration <detik>         Durasi uji (default: 30 detik)");
    println!("  --bypass                   Jalankan tanpa efek tone (dry only)");
}

fn print_devices() {
    println!("=== INPUT DEVICES ===");
    match list_input_devices() {
        Ok(devs) => {
            for (i, d) in devs.iter().enumerate() {
                println!(
                    "  [{i}] {}{}{}",
                    d.name,
                    if d.is_default { " [DEFAULT]" } else { "" },
                    if d.is_bluetooth { " [BLUETOOTH]" } else { "" },
                );
            }
        }
        Err(e) => eprintln!("Error enumerasi input: {e}"),
    }

    println!("\n=== OUTPUT DEVICES ===");
    match list_output_devices() {
        Ok(devs) => {
            for (i, d) in devs.iter().enumerate() {
                println!(
                    "  [{i}] {}{}{}{}",
                    d.name,
                    if d.is_default { " [DEFAULT]" } else { "" },
                    if d.is_virtual_cable {
                        " [VIRTUAL CABLE]"
                    } else {
                        ""
                    },
                    if d.is_bluetooth { " [BLUETOOTH]" } else { "" },
                );
            }
        }
        Err(e) => eprintln!("Error enumerasi output: {e}"),
    }
}

fn main() {
    tracing_subscriber::fmt::init();

    let args: Vec<String> = env::args().collect();
    let mut input = String::from("default");
    let mut output = String::from("default");
    let mut monitor: Option<String> = None;
    let mut buffer_frames: u32 = 256;
    let mut duration_secs: u64 = 30;
    let mut bypass = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return;
            }
            "--list" => {
                print_devices();
                return;
            }
            "--input" if i + 1 < args.len() => {
                input = args[i + 1].clone();
                i += 1;
            }
            "--output" if i + 1 < args.len() => {
                output = args[i + 1].clone();
                i += 1;
            }
            "--monitor" if i + 1 < args.len() => {
                monitor = Some(args[i + 1].clone());
                i += 1;
            }
            "--buffer" if i + 1 < args.len() => {
                buffer_frames = args[i + 1].parse().unwrap_or(256);
                i += 1;
            }
            "--duration" if i + 1 < args.len() => {
                duration_secs = args[i + 1].parse().unwrap_or(30);
                i += 1;
            }
            "--bypass" => {
                bypass = true;
            }
            other => {
                eprintln!("Argumen tidak dikenal: {other}");
                print_usage();
                return;
            }
        }
        i += 1;
    }

    println!("Memulai Phase 0 Audio Spike:");
    println!("  Input   : {input}");
    println!("  Output  : {output}");
    println!(
        "  Monitor : {}",
        monitor.as_deref().unwrap_or("(nonaktif)")
    );
    println!("  Buffer  : {buffer_frames} frames");
    println!("  Durasi  : {duration_secs} detik (target p95 < {LATENCY_TARGET_MS} ms)\n");

    let cfg = SpikeConfig {
        input_device: input,
        virtual_output_device: output,
        monitor_output_device: monitor,
        buffer_frames,
    };

    let (mut engine, handle) = match AudioEngine::start(cfg) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("Gagal memulai AudioEngine: {e}");
            std::process::exit(1);
        }
    };

    if bypass {
        let _ = handle.send(EngineCommand::SetVoiceBypass(true));
    }

    for sec in 1..=duration_secs {
        thread::sleep(Duration::from_secs(1));
        let m = engine.metrics();
        println!(
            "[{sec:>4}s] p50={:.2}ms p95={:.2}ms | fill={:.1}% drift={:+.1}ppm | in_pk={:.3} out_pk={:.3} | underrun={} overrun={}",
            m.p50_ms,
            m.p95_ms,
            m.fill_pct,
            m.drift_ppm,
            m.input_peak,
            m.output_peak,
            m.underruns,
            m.overruns
        );
    }

    let final_m = engine.metrics();
    engine.stop();
    println!("\n=== RINGKASAN PHASE 0 ===");
    println!(
        "Sample rate: {} Hz | Buffer: {} frames",
        final_m.sample_rate_hz, final_m.buffer_frames
    );
    println!(
        "Latency p50: {:.2} ms | p95: {:.2} ms (target < {LATENCY_TARGET_MS} ms)",
        final_m.p50_ms, final_m.p95_ms
    );
    println!(
        "Drift akhir: {:+.1} ppm | Underruns: {} | Overruns: {}",
        final_m.drift_ppm, final_m.underruns, final_m.overruns
    );
}
