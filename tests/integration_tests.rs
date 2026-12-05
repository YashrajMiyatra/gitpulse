use std::fs;
use std::path::Path;
use std::process::Command;

use gitpulse::analyzer::{analyze_repo, AnalyzeOptions};
use gitpulse::output::evaluate_gates;
use gitpulse::svg::render_repo_card_svg;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .expect("failed to run git in test");
    assert!(status.success(), "git {:?} failed", args);
}

#[test]
fn end_to_end_repo_analysis_and_svg_export() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();

    git(root, &["init", "-b", "main"]);
    git(root, &["config", "user.name", "Alice"]);
    git(root, &["config", "user.email", "alice@example.com"]);

    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("src/engine.rs"),
        "// core engine\npub fn run() -> i32 { 42 }\n",
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "feat: initialize engine"]);

    git(root, &["config", "user.name", "Bob"]);
    git(root, &["config", "user.email", "bob@example.com"]);
    fs::write(
        root.join("src/engine.rs"),
        "// core engine\npub fn run() -> i32 {\n    let x = 21;\n    x * 2\n}\n",
    )
    .unwrap();
    fs::write(root.join("big_asset.bin"), vec![7u8; 160 * 1024]).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "fix: double value and add asset"]);

    let report = analyze_repo(
        root,
        &AnalyzeOptions {
            since: None,
            top: 10,
            min_blob_kb: 100,
        },
    )
    .unwrap();

    assert_eq!(report.branch, "main");
    assert_eq!(report.summary.total_commits, 2);
    assert_eq!(report.summary.contributor_count, 2);
    assert_eq!(report.hotspots[0].path, "src/engine.rs");
    assert_eq!(report.large_blobs.len(), 1);
    assert_eq!(report.large_blobs[0].path, "big_asset.bin");
    assert!(report
        .languages
        .iter()
        .any(|l| l.language == "Rust" && l.files == 1));

    let violations = evaluate_gates(&report, Some(1), Some(0.1));
    assert_eq!(violations.len(), 2);

    let svg = render_repo_card_svg(&report);
    assert!(svg.contains("GitPulse Intelligence"));
    assert!(svg.contains("src/engine.rs"));
}
