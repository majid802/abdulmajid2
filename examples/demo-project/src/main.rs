//! ctxpack command-line entry point.
//!
//! All real work lives in `lib.rs` so it can be unit-tested;
//! this file only connects the terminal to the library:
//! parse arguments, scan, render, print or save, and report
//! errors with a non-zero exit code.

use std::env;
use std::fs;
use std::process::ExitCode;

use ctxpack::{parse_args, render_json, render_markdown, scan, OutputFormat, ParseResult, HELP};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    let config = match parse_args(&args) {
        Ok(ParseResult::Help) => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Ok(ParseResult::Version) => {
            println!("ctxpack {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(ParseResult::Run(config)) => config,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    };

    let report = match scan(&config) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("error: could not scan '{}': {error}", config.root.display());
            return ExitCode::FAILURE;
        }
    };

    let rendered = match config.format {
        OutputFormat::Markdown => render_markdown(&report, &config),
        OutputFormat::Json => render_json(&report, &config),
    };

    match &config.output {
        Some(path) => match fs::write(path, &rendered) {
            Ok(()) => {
                eprintln!(
                    "ctxpack: wrote {} ({} files, ~{} tokens)",
                    path.display(),
                    report.files.len(),
                    report.total_tokens()
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: could not write '{}': {error}", path.display());
                ExitCode::FAILURE
            }
        },
        None => {
            print!("{rendered}");
            ExitCode::SUCCESS
        }
    }
}
