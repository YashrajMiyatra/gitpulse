use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::model::RepoReport;

/// Prints a concise, human-readable repository intelligence report to stdout.
pub fn print_summary(report: &RepoReport) {
    println!(
        "GitPulse Report :: {} (branch: {})  [Health: {} {}/100]  ({} ms)",
        report.repo_name,
        report.branch,
        report.health.grade,
        report.health.overall,
        report.analysis_ms
    );
    println!("{}", "=".repeat(78));
    println!(
        "Commits: {}  |  Authors: {}  |  Bus Factor (50%/80%): {}/{}  |  Streak: {}d (best {}d)",
        report.summary.total_commits,
        report.summary.contributor_count,
        report.bus_factor.global_bus_factor_50,
        report.bus_factor.global_bus_factor_80,
        report.summary.current_streak_days,
        report.summary.longest_streak_days,
    );
    println!(
        "Files: {}  |  Code LOC: {}  |  Comments: {}  |  Churn: +{} / -{}",
        report.summary.total_files,
        report.summary.total_code_lines,
        report.summary.total_comment_lines,
        report.summary.total_insertions,
        report.summary.total_deletions,
    );

    println!("\n[Health Findings]");
    for f in &report.health.findings {
        println!("  - {f}");
    }

    if !report.languages.is_empty() {
        println!("\n[Top Languages]");
        for l in report.languages.iter().take(6) {
            println!(
                "  {:<14} {:>5.1}%  ({:>5} files, {:>7} code LOC)",
                l.language, l.share_percent, l.files, l.code_lines
            );
        }
    }

    print_hotspots_table(report);
    print_bloat_table(report);
}

/// Prints the churn x complexity hotspot table.
pub fn print_hotspots_table(report: &RepoReport) {
    println!("\n[Code Churn x Complexity Hotspots]");
    if report.hotspots.is_empty() {
        println!("  (no hotspots found)");
        return;
    }
    println!(
        "  {:<42} {:>7} {:>8} {:>7} {:>8}  Lead Author",
        "File", "Commits", "Churn", "Lines", "Risk"
    );
    println!("  {}", "-".repeat(86));
    for h in &report.hotspots {
        println!(
            "  {:<42} {:>7} {:>8} {:>7} {:>8.1}  {}",
            truncate_left(&h.path, 42),
            h.commits,
            h.churn,
            h.lines,
            h.risk_score,
            h.primary_author
        );
    }
}

/// Prints large historical Git blobs discovered in object history.
pub fn print_bloat_table(report: &RepoReport) {
    println!("\n[Historical Large Blobs]");
    if report.large_blobs.is_empty() {
        println!("  (no historical blobs above threshold)");
        return;
    }
    println!("  {:<14} {:>12}  Path", "Object", "Size");
    println!("  {}", "-".repeat(72));
    for b in &report.large_blobs {
        println!(
            "  {:<14} {:>12}  {}",
            b.oid,
            format_bytes(b.size_bytes),
            b.path
        );
    }
}

/// Serializes any value as pretty JSON to stdout and optionally writes it to disk.
pub fn emit_json<T: Serialize>(value: &T, out_path: Option<&Path>) -> Result<()> {
    let json = serde_json::to_string_pretty(value).context("failed to serialize JSON")?;
    if let Some(path) = out_path {
        std::fs::write(path, &json)
            .with_context(|| format!("failed to write JSON report to {}", path.display()))?;
    } else {
        println!("{json}");
    }
    Ok(())
}

/// Checks optional CI quality gates and returns failure reasons if breached.
pub fn evaluate_gates(
    report: &RepoReport,
    fail_on_bus_factor: Option<usize>,
    max_blob_mb: Option<f64>,
) -> Vec<String> {
    let mut violations = Vec::new();
    if let Some(threshold) = fail_on_bus_factor {
        if report.bus_factor.global_bus_factor_50 <= threshold {
            violations.push(format!(
                "Global bus factor (50%) is {}, which is <= threshold {}",
                report.bus_factor.global_bus_factor_50, threshold
            ));
        }
    }
    if let Some(max_mb) = max_blob_mb {
        if let Some(biggest) = report.large_blobs.first() {
            let mb = biggest.size_bytes as f64 / (1024.0 * 1024.0);
            if mb > max_mb {
                violations.push(format!(
                    "Historical blob '{}' is {:.2} MiB, exceeding limit {:.2} MiB",
                    biggest.path, mb, max_mb
                ));
            }
        }
    }
    violations
}

/// Formats byte counts using binary IEC units.
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn truncate_left(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 4 {
        return s.to_string();
    }
    let tail: String = chars[chars.len() - (max_chars - 3)..].iter().collect();
    format!("...{tail}")
}
