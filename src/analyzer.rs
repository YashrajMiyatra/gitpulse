use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDate, Timelike, Utc};

use crate::git::{read_commit_history, read_repo_metadata, scan_large_blobs, RawCommit};
use crate::languages::{scan_workspace, WorkspaceScan};
use crate::model::{
    BlobEntry, BusFactorReport, CommitTypeBreakdown, ContributorStat, FileHotspot, HealthScore,
    ModuleOwnership, RepoReport, RepoSummary, WeeklyBucket,
};

/// Configuration knobs for analyzing a Git repository.
#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    pub since: Option<String>,
    pub top: usize,
    pub min_blob_kb: u64,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        Self {
            since: None,
            top: 15,
            min_blob_kb: 100,
        }
    }
}

/// Runs full repository intelligence analysis on `path`.
pub fn analyze_repo(path: &Path, opts: &AnalyzeOptions) -> Result<RepoReport> {
    let started = Instant::now();
    let meta = read_repo_metadata(path)?;

    // Run git history, blob scan, and parallel workspace scan concurrently.
    let root_for_log = meta.root.clone();
    let since = opts.since.clone();
    let root_for_blobs = meta.root.clone();
    let min_bytes = opts.min_blob_kb * 1024;
    let blob_limit = opts.top.max(10);

    let (commits_res, (blobs_res, scan)) = rayon::join(
        || read_commit_history(&root_for_log, since.as_deref()),
        || {
            rayon::join(
                || scan_large_blobs(&root_for_blobs, min_bytes, blob_limit),
                || scan_workspace(&meta.root),
            )
        },
    );

    let commits = commits_res?;
    let large_blobs = blobs_res?;
    let report = build_report(
        &meta,
        &commits,
        scan,
        large_blobs,
        opts.top,
        started.elapsed().as_millis(),
    );
    Ok(report)
}

/// Pure computation stage turning raw commits and workspace scan into a `RepoReport`.
pub fn build_report(
    meta: &crate::git::RepoMetadata,
    commits: &[RawCommit],
    scan: WorkspaceScan,
    large_blobs: Vec<BlobEntry>,
    top: usize,
    analysis_ms: u128,
) -> RepoReport {
    let mut author_acc: HashMap<String, AuthorAcc> = HashMap::new();
    let mut file_acc: HashMap<String, FileAcc> = HashMap::new();
    let mut module_acc: HashMap<String, HashMap<String, usize>> = HashMap::new();
    let mut active_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    let mut hourly = [0u32; 24];
    let mut commit_types = CommitTypeBreakdown::default();
    let mut total_insertions = 0u64;
    let mut total_deletions = 0u64;

    for c in commits {
        let day = c.timestamp.date_naive();
        active_dates.insert(day);
        hourly[c.timestamp.hour() as usize] += 1;
        classify_subject(&c.subject, &mut commit_types);

        let author_key = format!("{} <{}>", c.author_name, c.author_email);
        let a_entry = author_acc.entry(author_key).or_insert_with(|| AuthorAcc {
            name: c.author_name.clone(),
            email: c.author_email.clone(),
            commits: 0,
            insertions: 0,
            deletions: 0,
            files: HashSet::new(),
            last_commit_at: None,
        });
        a_entry.commits += 1;
        a_entry.last_commit_at = Some(
            a_entry
                .last_commit_at
                .map_or(c.timestamp, |prev| prev.max(c.timestamp)),
        );

        let mut commit_modules: HashSet<String> = HashSet::new();
        for f in &c.files {
            total_insertions += f.insertions;
            total_deletions += f.deletions;
            a_entry.insertions += f.insertions;
            a_entry.deletions += f.deletions;
            a_entry.files.insert(f.path.clone());

            let f_entry = file_acc.entry(f.path.clone()).or_default();
            f_entry.commits += 1;
            f_entry.insertions += f.insertions;
            f_entry.deletions += f.deletions;
            *f_entry.authors.entry(c.author_name.clone()).or_insert(0) += 1;

            let module = top_level_module(&f.path);
            commit_modules.insert(module);
        }

        for m in commit_modules {
            *module_acc
                .entry(m)
                .or_default()
                .entry(c.author_name.clone())
                .or_insert(0) += 1;
        }
    }

    let total_commits = commits.len();
    let mut contributors: Vec<ContributorStat> = author_acc
        .into_values()
        .map(|a| ContributorStat {
            name: a.name,
            email: a.email,
            commits: a.commits,
            share_percent: percentage(a.commits, total_commits),
            insertions: a.insertions,
            deletions: a.deletions,
            files_touched: a.files.len(),
            last_commit_at: a.last_commit_at,
        })
        .collect();
    contributors.sort_by(|a, b| {
        b.commits
            .cmp(&a.commits)
            .then(b.insertions.cmp(&a.insertions))
    });

    let bus_factor = compute_bus_factor(&contributors, module_acc, total_commits);

    // Only surface hotspots for files that still exist in the working tree or had high churn.
    let mut hotspots: Vec<FileHotspot> = file_acc
        .into_iter()
        .map(|(path, acc)| {
            let lines = scan.file_lines.get(&path).copied().unwrap_or(0);
            let churn = acc.insertions + acc.deletions;
            let risk_score = (acc.commits as f64)
                * ((1.0 + churn as f64).ln())
                * ((1.0 + lines as f64).ln().max(1.0));
            let primary_author = acc
                .authors
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map(|(name, _)| name)
                .unwrap_or_else(|| "unknown".to_string());

            FileHotspot {
                path,
                commits: acc.commits,
                insertions: acc.insertions,
                deletions: acc.deletions,
                churn,
                lines,
                risk_score,
                primary_author,
            }
        })
        .collect();
    hotspots.sort_by(|a, b| {
        b.risk_score
            .partial_cmp(&a.risk_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hotspots.truncate(top);

    let (current_streak_days, longest_streak_days) = compute_streaks(&active_dates);
    let first_commit_at = commits.iter().map(|c| c.timestamp).min();
    let last_commit_at = commits.iter().map(|c| c.timestamp).max();

    let summary = RepoSummary {
        total_commits,
        active_days: active_dates.len(),
        current_streak_days,
        longest_streak_days,
        contributor_count: contributors.len(),
        total_files: scan.total_files,
        total_code_lines: scan.total_code_lines,
        total_comment_lines: scan.total_comment_lines,
        total_blank_lines: scan.total_blank_lines,
        total_bytes: scan.total_bytes,
        total_insertions,
        total_deletions,
        first_commit_at,
        last_commit_at,
        branch_count: meta.branch_count,
        tag_count: meta.tag_count,
    };

    let weekly_activity = compute_weekly_buckets(commits, 20);
    let health = compute_health_score(&summary, &bus_factor, &hotspots, &large_blobs);

    let mut contributors_top = contributors;
    contributors_top.truncate(top);

    RepoReport {
        repo_name: meta.name.clone(),
        repo_path: meta.root.display().to_string(),
        branch: meta.branch.clone(),
        remote_url: meta.remote_url.clone(),
        generated_at: Utc::now(),
        analysis_ms,
        summary,
        health,
        hotspots,
        contributors: contributors_top,
        bus_factor,
        languages: scan.languages,
        large_blobs,
        weekly_activity,
        commit_types,
        hourly_distribution: hourly,
    }
}

struct AuthorAcc {
    name: String,
    email: String,
    commits: usize,
    insertions: u64,
    deletions: u64,
    files: HashSet<String>,
    last_commit_at: Option<chrono::DateTime<Utc>>,
}

#[derive(Default)]
struct FileAcc {
    commits: usize,
    insertions: u64,
    deletions: u64,
    authors: HashMap<String, usize>,
}

fn top_level_module(path: &str) -> String {
    match path.split_once('/') {
        Some((dir, _)) if !dir.is_empty() => dir.to_string(),
        _ => "<root>".to_string(),
    }
}

fn classify_subject(subject: &str, out: &mut CommitTypeBreakdown) {
    let lower = subject.trim().to_ascii_lowercase();
    if lower.starts_with("feat") {
        out.feat += 1;
    } else if lower.starts_with("fix") {
        out.fix += 1;
    } else if lower.starts_with("refactor") {
        out.refactor += 1;
    } else if lower.starts_with("docs") {
        out.docs += 1;
    } else if lower.starts_with("test") {
        out.test += 1;
    } else if lower.starts_with("chore") || lower.starts_with("ci") || lower.starts_with("build") {
        out.chore += 1;
    } else {
        out.other += 1;
    }
}

fn compute_bus_factor(
    contributors: &[ContributorStat],
    module_acc: HashMap<String, HashMap<String, usize>>,
    total_commits: usize,
) -> BusFactorReport {
    let counts: Vec<usize> = contributors.iter().map(|c| c.commits).collect();
    let global_bus_factor_50 = threshold_count(&counts, total_commits, 0.50);
    let global_bus_factor_80 = threshold_count(&counts, total_commits, 0.80);
    let top_contributor_share = contributors.first().map_or(0.0, |c| c.share_percent);

    let mut modules: Vec<ModuleOwnership> = module_acc
        .into_iter()
        .map(|(module, author_map)| {
            let total: usize = author_map.values().sum();
            let mut pairs: Vec<(String, usize)> = author_map.into_iter().collect();
            pairs.sort_by_key(|a| std::cmp::Reverse(a.1));
            let sorted_counts: Vec<usize> = pairs.iter().map(|(_, n)| *n).collect();
            let (lead_author, lead_commits) = pairs
                .into_iter()
                .next()
                .unwrap_or_else(|| ("unknown".to_string(), 0));
            ModuleOwnership {
                module,
                commits: total,
                bus_factor_50: threshold_count(&sorted_counts, total, 0.50),
                lead_author,
                lead_share_percent: percentage(lead_commits, total),
            }
        })
        .collect();
    modules.sort_by_key(|a| std::cmp::Reverse(a.commits));
    modules.truncate(12);

    BusFactorReport {
        global_bus_factor_50,
        global_bus_factor_80,
        top_contributor_share,
        modules,
    }
}

fn threshold_count(sorted_desc: &[usize], total: usize, ratio: f64) -> usize {
    if total == 0 || sorted_desc.is_empty() {
        return 0;
    }
    let target = ((total as f64) * ratio).ceil() as usize;
    let mut running = 0usize;
    for (idx, count) in sorted_desc.iter().enumerate() {
        running += count;
        if running >= target {
            return idx + 1;
        }
    }
    sorted_desc.len()
}

fn compute_streaks(dates: &BTreeSet<NaiveDate>) -> (usize, usize) {
    if dates.is_empty() {
        return (0, 0);
    }
    let ordered: Vec<NaiveDate> = dates.iter().copied().collect();
    let mut longest = 1usize;
    let mut current_run = 1usize;
    for pair in ordered.windows(2) {
        if pair[1] == pair[0] + Duration::days(1) {
            current_run += 1;
            longest = longest.max(current_run);
        } else {
            current_run = 1;
        }
    }

    let today = Utc::now().date_naive();
    let last = *ordered.last().unwrap();
    let current = if last == today || last == today - Duration::days(1) {
        current_run
    } else {
        0
    };
    (current, longest)
}

fn compute_weekly_buckets(commits: &[RawCommit], weeks: usize) -> Vec<WeeklyBucket> {
    let today = Utc::now().date_naive();
    let days_since_mon = today.weekday().num_days_from_monday() as i64;
    let current_monday = today - Duration::days(days_since_mon);

    let mut counts: HashMap<NaiveDate, usize> = HashMap::new();
    for c in commits {
        let d = c.timestamp.date_naive();
        let monday = d - Duration::days(d.weekday().num_days_from_monday() as i64);
        *counts.entry(monday).or_insert(0) += 1;
    }

    (0..weeks)
        .rev()
        .map(|offset| {
            let week_monday = current_monday - Duration::weeks(offset as i64);
            WeeklyBucket {
                week_start: week_monday.format("%Y-%m-%d").to_string(),
                commits: counts.get(&week_monday).copied().unwrap_or(0),
            }
        })
        .collect()
}

fn compute_health_score(
    summary: &RepoSummary,
    bus_factor: &BusFactorReport,
    hotspots: &[FileHotspot],
    large_blobs: &[BlobEntry],
) -> HealthScore {
    let mut findings = Vec::new();

    // Bus factor score (0..100): solo projects get 55 baseline; multi-author rises up to 100.
    let bus_factor_score = match bus_factor.global_bus_factor_50 {
        0 => 40,
        1 => {
            if summary.contributor_count <= 1 {
                findings
                    .push("Single contributor detected (solo maintainer bus factor = 1).".into());
                60
            } else {
                findings.push(format!(
                    "Bus factor 50% is 1: top author holds {:.0}% of commits.",
                    bus_factor.top_contributor_share
                ));
                65
            }
        }
        2 => 84,
        3 => 94,
        _ => 100,
    };

    // Activity score based on commit depth, active days, and recency.
    let recency_bonus = summary.last_commit_at.map_or(0, |last| {
        let days = (Utc::now() - last).num_days();
        if days <= 14 {
            35
        } else if days <= 60 {
            25
        } else if days <= 180 {
            12
        } else {
            0
        }
    });
    let volume_pts = ((summary.total_commits.min(200) as f64 / 200.0) * 40.0) as u8;
    let cadence_pts = ((summary.active_days.min(60) as f64 / 60.0) * 25.0) as u8;
    let activity_score = (recency_bonus + volume_pts + cadence_pts).min(100);

    // Hygiene score penalizes large binary blobs in git history & missing comments/docs.
    let max_blob_mb = large_blobs
        .first()
        .map_or(0.0, |b| b.size_bytes as f64 / (1024.0 * 1024.0));
    let mut hygiene_score: i32 = 100;
    if max_blob_mb >= 10.0 {
        hygiene_score -= 35;
        findings.push(format!(
            "Large historical blob detected ({:.1} MiB at {}).",
            max_blob_mb, large_blobs[0].path
        ));
    } else if max_blob_mb >= 1.0 {
        hygiene_score -= 15;
        findings.push(format!(
            "Moderate historical blob ({:.2} MiB at {}).",
            max_blob_mb, large_blobs[0].path
        ));
    }
    if summary.total_code_lines > 500 && summary.total_comment_lines == 0 {
        hygiene_score -= 10;
        findings.push("Zero source comments detected across codebase.".into());
    }
    let hygiene_score = hygiene_score.clamp(0, 100) as u8;

    // Modularity score penalizes giant monolithic hotspot files.
    let largest_hotspot_lines = hotspots.iter().map(|h| h.lines).max().unwrap_or(0);
    let modularity_score = if largest_hotspot_lines > 1500 {
        findings.push(format!(
            "Oversized hotspot file ({largest_hotspot_lines} lines) — consider splitting."
        ));
        60
    } else if largest_hotspot_lines > 800 {
        80
    } else {
        96
    };

    let overall = ((bus_factor_score as f64 * 0.25)
        + (activity_score as f64 * 0.30)
        + (hygiene_score as f64 * 0.25)
        + (modularity_score as f64 * 0.20))
        .round()
        .clamp(0.0, 100.0) as u8;

    let grade = match overall {
        95..=100 => "S",
        88..=94 => "A+",
        80..=87 => "A",
        72..=79 => "A-",
        64..=71 => "B+",
        55..=63 => "B",
        _ => "C",
    }
    .to_string();

    if findings.is_empty() {
        findings.push("Repository passes all bus-factor, bloat, and modularity checks.".into());
    }

    HealthScore {
        overall,
        grade,
        bus_factor_score,
        activity_score,
        hygiene_score,
        modularity_score,
        findings,
    }
}

fn percentage(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        (part as f64 / total as f64) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{RawFileChange, RepoMetadata};
    use std::path::PathBuf;

    #[test]
    fn computes_bus_factor_and_hotspots_accurately() {
        let meta = RepoMetadata {
            root: PathBuf::from("."),
            name: "demo".into(),
            branch: "main".into(),
            remote_url: None,
            branch_count: 1,
            tag_count: 0,
        };
        let now = Utc::now();
        let commits = vec![
            RawCommit {
                hash: "1".into(),
                author_name: "Alice".into(),
                author_email: "a@x.dev".into(),
                timestamp: now,
                subject: "feat: core".into(),
                files: vec![RawFileChange {
                    path: "src/engine.rs".into(),
                    insertions: 120,
                    deletions: 10,
                }],
            },
            RawCommit {
                hash: "2".into(),
                author_name: "Bob".into(),
                author_email: "b@x.dev".into(),
                timestamp: now - Duration::days(1),
                subject: "fix: edge case".into(),
                files: vec![RawFileChange {
                    path: "src/engine.rs".into(),
                    insertions: 25,
                    deletions: 12,
                }],
            },
        ];
        let mut file_lines = HashMap::new();
        file_lines.insert("src/engine.rs".to_string(), 300);

        let scan = WorkspaceScan {
            languages: vec![],
            file_lines,
            total_files: 1,
            total_code_lines: 280,
            total_comment_lines: 20,
            total_blank_lines: 0,
            total_bytes: 9000,
        };

        let report = build_report(&meta, &commits, scan, vec![], 10, 5);
        assert_eq!(report.summary.total_commits, 2);
        assert_eq!(report.bus_factor.global_bus_factor_50, 1);
        assert_eq!(report.bus_factor.global_bus_factor_80, 2);
        assert_eq!(report.hotspots[0].path, "src/engine.rs");
        assert_eq!(report.commit_types.feat, 1);
        assert_eq!(report.commit_types.fix, 1);
    }
}
