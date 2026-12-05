use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;

use gitpulse::analyzer::{analyze_repo, AnalyzeOptions};
use gitpulse::cli::{Cli, Commands};
use gitpulse::output::{
    emit_json, evaluate_gates, print_bloat_table, print_hotspots_table, print_summary,
};
use gitpulse::svg::render_repo_card_svg;
use gitpulse::tui::run_tui;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let opts = AnalyzeOptions {
        since: cli.common.since.clone(),
        top: cli.common.top,
        min_blob_kb: cli.common.min_blob_kb,
    };

    let report = analyze_repo(&cli.common.path, &opts)?;

    match cli.command.unwrap_or(Commands::Tui) {
        Commands::Tui => {
            run_tui(&report)?;
        }
        Commands::Analyze {
            json,
            out,
            fail_on_bus_factor,
            max_blob_mb,
        } => {
            if json || out.is_some() {
                emit_json(&report, out.as_deref())?;
            } else {
                print_summary(&report);
            }

            let violations = evaluate_gates(&report, fail_on_bus_factor, max_blob_mb);
            if !violations.is_empty() {
                for v in violations {
                    eprintln!("gate failed: {v}");
                }
                return Ok(ExitCode::from(2));
            }
        }
        Commands::Hotspots { json } => {
            if json {
                emit_json(&report.hotspots, None)?;
            } else {
                print_hotspots_table(&report);
            }
        }
        Commands::Bloat { json } => {
            if json {
                emit_json(&report.large_blobs, None)?;
            } else {
                print_bloat_table(&report);
            }
        }
        Commands::Svg { out } => {
            let svg = render_repo_card_svg(&report);
            std::fs::write(&out, svg)
                .with_context(|| format!("failed to write SVG card to {}", out.display()))?;
            println!("Wrote SVG repository health card to {}", out.display());
        }
    }

    Ok(ExitCode::SUCCESS)
}
