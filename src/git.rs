use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use chrono::{DateTime, TimeZone, Utc};

use crate::model::BlobEntry;

/// Parsed commit record extracted from `git log --numstat`.
#[derive(Debug, Clone)]
pub struct RawCommit {
    pub hash: String,
    pub author_name: String,
    pub author_email: String,
    pub timestamp: DateTime<Utc>,
    pub subject: String,
    pub files: Vec<RawFileChange>,
}

/// Per-file numstat delta within a single commit.
#[derive(Debug, Clone)]
pub struct RawFileChange {
    pub path: String,
    pub insertions: u64,
    pub deletions: u64,
}

/// Basic repository metadata queried from Git refs.
#[derive(Debug, Clone)]
pub struct RepoMetadata {
    pub root: PathBuf,
    pub name: String,
    pub branch: String,
    pub remote_url: Option<String>,
    pub branch_count: usize,
    pub tag_count: usize,
}

/// Resolves repository root and basic metadata for `path`.
pub fn read_repo_metadata(path: &Path) -> Result<RepoMetadata> {
    let root_raw = run_git_text(path, &["rev-parse", "--show-toplevel"])
        .with_context(|| format!("'{}' is not inside a Git repository", path.display()))?;
    let root = PathBuf::from(root_raw.trim());

    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "repository".to_string());

    let branch = run_git_text(&root, &["symbolic-ref", "--short", "HEAD"])
        .or_else(|_| run_git_text(&root, &["rev-parse", "--short", "HEAD"]))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "HEAD".to_string());

    let remote_url = run_git_text(&root, &["remote", "get-url", "origin"])
        .ok()
        .map(|s| sanitize_remote_url(s.trim()))
        .filter(|s| !s.is_empty());

    let branch_count = run_git_text(
        &root,
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    )
    .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
    .unwrap_or(0);

    let tag_count = run_git_text(&root, &["tag", "--list"])
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);

    Ok(RepoMetadata {
        root,
        name,
        branch,
        remote_url,
        branch_count,
        tag_count,
    })
}

/// Streams and parses commit history with `--numstat` deltas.
pub fn read_commit_history(root: &Path, since: Option<&str>) -> Result<Vec<RawCommit>> {
    // Handle unborn repositories (0 commits) gracefully.
    if run_git_text(root, &["rev-parse", "--verify", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }

    let mut args = vec![
        "log".to_string(),
        "--no-renames".to_string(),
        "--numstat".to_string(),
        "--date=unix".to_string(),
        "--pretty=format:@@@%H%x00%an%x00%ae%x00%at%x00%s".to_string(),
    ];
    if let Some(since_expr) = since {
        args.push(format!("--since={since_expr}"));
    }

    let mut child = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to execute `git log`")?;

    let stdout = child
        .stdout
        .take()
        .context("failed to capture `git log` stdout")?;
    let reader = BufReader::with_capacity(256 * 1024, stdout);
    let commits = parse_git_log_lines(reader.lines().map_while(Result::ok));

    let status = child.wait().context("failed waiting for `git log`")?;
    if !status.success() {
        bail!("`git log` exited with status {status}");
    }
    Ok(commits)
}

/// Scans all reachable Git objects and returns blobs >= `min_bytes`, sorted descending.
pub fn scan_large_blobs(root: &Path, min_bytes: u64, limit: usize) -> Result<Vec<BlobEntry>> {
    if run_git_text(root, &["rev-parse", "--verify", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }

    let rev_list = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-list", "--objects", "--all"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to start `git rev-list`")?;

    let rev_stdout = rev_list
        .stdout
        .context("failed to capture `git rev-list` stdout")?;

    let mut cat_file = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "cat-file",
            "--batch-check=%(objecttype)\t%(objectname)\t%(objectsize)\t%(rest)",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to start `git cat-file --batch-check`")?;

    let mut cat_stdin = cat_file
        .stdin
        .take()
        .context("failed to open `git cat-file` stdin")?;

    // Stream object list lines into cat-file on a worker thread to avoid pipe deadlocks.
    let writer_handle = std::thread::spawn(move || -> std::io::Result<()> {
        let mut reader = BufReader::new(rev_stdout);
        let mut buf = String::new();
        while reader.read_line(&mut buf)? > 0 {
            cat_stdin.write_all(buf.as_bytes())?;
            buf.clear();
        }
        Ok(())
    });

    let cat_stdout = cat_file
        .stdout
        .take()
        .context("failed to capture `git cat-file` stdout")?;
    let mut blobs = Vec::new();
    for line in BufReader::new(cat_stdout).lines().map_while(Result::ok) {
        if let Some(entry) = parse_cat_file_line(&line, min_bytes) {
            blobs.push(entry);
        }
    }

    let _ = writer_handle.join();
    let _ = cat_file.wait();

    blobs.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    blobs.truncate(limit);
    Ok(blobs)
}

/// Parses `git log --numstat --pretty=format:@@@...` line streams into `RawCommit`s.
pub fn parse_git_log_lines<I>(lines: I) -> Vec<RawCommit>
where
    I: IntoIterator<Item = String>,
{
    let mut commits = Vec::new();
    let mut current: Option<RawCommit> = None;

    for line in lines {
        if let Some(header) = line.strip_prefix("@@@") {
            if let Some(prev) = current.take() {
                commits.push(prev);
            }
            current = parse_commit_header(header);
            continue;
        }

        if line.is_empty() {
            continue;
        }

        if let Some(ref mut commit) = current {
            if let Some(change) = parse_numstat_line(&line) {
                commit.files.push(change);
            }
        }
    }

    if let Some(last) = current {
        commits.push(last);
    }
    commits
}

fn parse_commit_header(header: &str) -> Option<RawCommit> {
    let mut parts = header.splitn(5, '\0');
    let hash = parts.next()?.to_string();
    let author_name = parts.next()?.to_string();
    let author_email = parts.next()?.to_string();
    let ts_secs: i64 = parts.next()?.trim().parse().ok()?;
    let subject = parts.next().unwrap_or_default().to_string();
    let timestamp = Utc.timestamp_opt(ts_secs, 0).single()?;

    Some(RawCommit {
        hash,
        author_name,
        author_email,
        timestamp,
        subject,
        files: Vec::new(),
    })
}

fn parse_numstat_line(line: &str) -> Option<RawFileChange> {
    let mut parts = line.splitn(3, '\t');
    let ins_raw = parts.next()?;
    let del_raw = parts.next()?;
    let path = parts.next()?.trim();
    if path.is_empty() {
        return None;
    }

    // Binary files report "-" for insertions and deletions; treat as 0 line delta.
    let insertions = ins_raw.parse::<u64>().unwrap_or(0);
    let deletions = del_raw.parse::<u64>().unwrap_or(0);

    Some(RawFileChange {
        path: path.replace('\\', "/"),
        insertions,
        deletions,
    })
}

fn parse_cat_file_line(line: &str, min_bytes: u64) -> Option<BlobEntry> {
    let mut parts = line.splitn(4, '\t');
    let obj_type = parts.next()?;
    if obj_type != "blob" {
        return None;
    }
    let oid = parts.next()?;
    let size_bytes: u64 = parts.next()?.trim().parse().ok()?;
    if size_bytes < min_bytes {
        return None;
    }
    let path = parts.next().unwrap_or("<unnamed>").trim();
    Some(BlobEntry {
        oid: oid.chars().take(12).collect(),
        size_bytes,
        path: if path.is_empty() {
            "<unnamed>".to_string()
        } else {
            path.to_string()
        },
    })
}

fn run_git_text(cwd: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .with_context(|| format!("failed to run `git {}`", args.join(" ")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("`git {}` failed: {}", args.join(" "), stderr.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn sanitize_remote_url(url: &str) -> String {
    // Strip embedded credentials like https://user:token@github.com/...
    if let Some(scheme_idx) = url.find("://") {
        let after_scheme = &url[scheme_idx + 3..];
        if let Some(at_idx) = after_scheme.find('@') {
            return format!("{}{}", &url[..scheme_idx + 3], &after_scheme[at_idx + 1..]);
        }
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_log_stream_including_binary_files() {
        let lines = vec![
            "@@@abc123\0Alice\0alice@example.com\x001700000000\0feat: add parser".to_string(),
            "42\t7\tsrc/main.rs".to_string(),
            "-\t-\tassets/logo.png".to_string(),
            "".to_string(),
            "@@@def456\0Bob\0bob@example.com\x001700003600\0fix: handle empty line".to_string(),
            "3\t1\tsrc/lib.rs".to_string(),
        ];

        let parsed = parse_git_log_lines(lines);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].author_name, "Alice");
        assert_eq!(parsed[0].files.len(), 2);
        assert_eq!(parsed[0].files[0].insertions, 42);
        assert_eq!(parsed[0].files[1].insertions, 0);
        assert_eq!(parsed[1].subject, "fix: handle empty line");
    }

    #[test]
    fn strips_credentials_from_remote_urls() {
        assert_eq!(
            sanitize_remote_url("https://ghp_secret@github.com/user/repo.git"),
            "https://github.com/user/repo.git"
        );
        assert_eq!(
            sanitize_remote_url("git@github.com:user/repo.git"),
            "git@github.com:user/repo.git"
        );
    }
}
