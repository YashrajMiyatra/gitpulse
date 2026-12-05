use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Top-level analysis report produced for a Git repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoReport {
    pub repo_name: String,
    pub repo_path: String,
    pub branch: String,
    pub remote_url: Option<String>,
    pub generated_at: DateTime<Utc>,
    pub analysis_ms: u128,
    pub summary: RepoSummary,
    pub health: HealthScore,
    pub hotspots: Vec<FileHotspot>,
    pub contributors: Vec<ContributorStat>,
    pub bus_factor: BusFactorReport,
    pub languages: Vec<LanguageStat>,
    pub large_blobs: Vec<BlobEntry>,
    pub weekly_activity: Vec<WeeklyBucket>,
    pub commit_types: CommitTypeBreakdown,
    pub hourly_distribution: [u32; 24],
}

/// High-level repository activity and structural counts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoSummary {
    pub total_commits: usize,
    pub active_days: usize,
    pub current_streak_days: usize,
    pub longest_streak_days: usize,
    pub contributor_count: usize,
    pub total_files: usize,
    pub total_code_lines: usize,
    pub total_comment_lines: usize,
    pub total_blank_lines: usize,
    pub total_bytes: u64,
    pub total_insertions: u64,
    pub total_deletions: u64,
    pub first_commit_at: Option<DateTime<Utc>>,
    pub last_commit_at: Option<DateTime<Utc>>,
    pub branch_count: usize,
    pub tag_count: usize,
}

/// Composite repository health grade and sub-scores (each 0-100).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthScore {
    pub overall: u8,
    pub grade: String,
    pub bus_factor_score: u8,
    pub activity_score: u8,
    pub hygiene_score: u8,
    pub modularity_score: u8,
    pub findings: Vec<String>,
}

/// High-churn file ranked by combined churn and current line count.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHotspot {
    pub path: String,
    pub commits: usize,
    pub insertions: u64,
    pub deletions: u64,
    pub churn: u64,
    pub lines: usize,
    pub risk_score: f64,
    pub primary_author: String,
}

/// Per-contributor commit and line-change statistics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContributorStat {
    pub name: String,
    pub email: String,
    pub commits: usize,
    pub share_percent: f64,
    pub insertions: u64,
    pub deletions: u64,
    pub files_touched: usize,
    pub last_commit_at: Option<DateTime<Utc>>,
}

/// Global and directory-level bus-factor metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusFactorReport {
    /// Minimum contributors needed to reach 50% of all commits.
    pub global_bus_factor_50: usize,
    /// Minimum contributors needed to reach 80% of all commits.
    pub global_bus_factor_80: usize,
    pub top_contributor_share: f64,
    pub modules: Vec<ModuleOwnership>,
}

/// Ownership concentration for a top-level directory or root bucket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleOwnership {
    pub module: String,
    pub commits: usize,
    pub bus_factor_50: usize,
    pub lead_author: String,
    pub lead_share_percent: f64,
}

/// Language-level file and LOC breakdown.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageStat {
    pub language: String,
    pub color: String,
    pub files: usize,
    pub code_lines: usize,
    pub comment_lines: usize,
    pub blank_lines: usize,
    pub bytes: u64,
    pub share_percent: f64,
}

/// Historical Git object occupying significant pack/repo size.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobEntry {
    pub oid: String,
    pub size_bytes: u64,
    pub path: String,
}

/// Commit volume grouped into ISO week buckets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeeklyBucket {
    pub week_start: String,
    pub commits: usize,
}

/// Conventional-commit style message classification counts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommitTypeBreakdown {
    pub feat: usize,
    pub fix: usize,
    pub refactor: usize,
    pub docs: usize,
    pub test: usize,
    pub chore: usize,
    pub other: usize,
}
