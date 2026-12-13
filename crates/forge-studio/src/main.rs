//! Binary entrypoint for `auto-forge.exe`.

use forge_studio::{run_headless_smoke, run_windowed_studio, StudioCliArgs};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = match StudioCliArgs::parse(std::env::args()) {
        Ok(args) => args,
        Err(err) => {
            eprintln!("auto-forge argument error: {err}");
            return ExitCode::from(2);
        }
    };

    if args.smoke_frames.is_some() {
        match run_headless_smoke(&args) {
            Ok(report) => {
                println!(
                    "auto-forge smoke ok: frames={} sha256={} adapter={}",
                    report.frames_rendered, report.composite_png_sha256, report.adapter.name
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("auto-forge smoke failed: {err}");
                ExitCode::from(1)
            }
        }
    } else if let Err(err) = run_windowed_studio(&args) {
        eprintln!("auto-forge launch failed: {err}");
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
