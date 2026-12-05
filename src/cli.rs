use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Blazing-fast Git repository intelligence CLI & interactive TUI.
#[derive(Debug, Parser)]
#[command(
    name = "gitpulse",
    version,
    about = "Git repository intelligence: churn hotspots, bus factor, history bloat & SVG health cards",
    long_about = None
)]
pub struct Cli {
    /// Subcommand to execute (defaults to launching the interactive TUI).
    #[command(subcommand)]
    pub command: Option<Commands>,

    #[command(flatten)]
    pub common: CommonArgs,
}

#[derive(Debug, Clone, Args)]
pub struct CommonArgs {
    /// Path to the Git repository to analyze.
    #[arg(short, long, default_value = ".", global = true)]
    pub path: PathBuf,

    /// Only include commits since a git-log date expression (e.g. "6 months ago", "2025-01-01").
    #[arg(long, global = true)]
    pub since: Option<String>,

    /// Maximum rows to display in hotspots, contributors, and bloat lists.
    #[arg(long, default_value_t = 15, global = true)]
    pub top: usize,

    /// Minimum historical blob size (in KiB) to report in the bloat audit.
    #[arg(long, default_value_t = 100, global = true)]
    pub min_blob_kb: u64,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Launch the interactive terminal dashboard (default).
    Tui,
    /// Print a full repository intelligence summary (or JSON for CI).
    Analyze {
        /// Output machine-readable JSON instead of terminal tables.
        #[arg(long)]
        json: bool,
        /// Write JSON report to a file path.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Fail with exit code 2 if global bus factor (50%) is <= this threshold.
        #[arg(long)]
        fail_on_bus_factor: Option<usize>,
        /// Fail with exit code 2 if any historical blob exceeds this size in MiB.
        #[arg(long)]
        max_blob_mb: Option<f64>,
    },
    /// Show top code churn x complexity hotspots.
    Hotspots {
        /// Output JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Audit largest historical blobs stored in Git objects.
    Bloat {
        /// Output JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Generate a shareable dark-mode SVG repository health card for READMEs.
    Svg {
        /// Output SVG file path.
        #[arg(short, long, default_value = "gitpulse-card.svg")]
        out: PathBuf,
    },
}
