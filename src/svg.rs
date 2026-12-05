use std::fmt::Write as _;

use crate::model::RepoReport;

/// Renders a GitHub-dark-themed SVG repository health card for README embedding.
pub fn render_repo_card_svg(report: &RepoReport) -> String {
    let width = 820;
    let height = 390;

    let grade_color = match report.health.grade.as_str() {
        "S" => "#ffd700",
        "A+" | "A" => "#3fb950",
        "A-" | "B+" => "#58a6ff",
        "B" => "#d29922",
        _ => "#f85149",
    };

    let mut lang_bar = String::new();
    let mut lang_legend = String::new();
    let bar_x = 32.0_f64;
    let bar_w = 756.0_f64;
    let mut cursor_x = bar_x;

    let visible_langs: Vec<_> = report.languages.iter().take(5).collect();
    for (idx, lang) in visible_langs.iter().enumerate() {
        let seg_w = if idx + 1 == visible_langs.len() {
            (bar_x + bar_w - cursor_x).max(2.0)
        } else {
            ((lang.share_percent / 100.0) * bar_w).max(2.0)
        };
        let _ = write!(
            lang_bar,
            r##"<rect x="{x:.1}" y="220" width="{w:.1}" height="10" fill="{c}" rx="2"/>"##,
            x = cursor_x,
            w = seg_w,
            c = xml_escape(&lang.color)
        );
        cursor_x += seg_w + 1.5;

        let lx = 32 + (idx % 3) * 255;
        let ly = 250 + (idx / 3) * 22;
        let _ = write!(
            lang_legend,
            r##"<circle cx="{cx}" cy="{cy}" r="5" fill="{c}"/><text x="{tx}" y="{ty}" class="muted">{name} {pct:.1}%</text>"##,
            cx = lx + 5,
            cy = ly - 4,
            c = xml_escape(&lang.color),
            tx = lx + 16,
            ty = ly,
            name = xml_escape(&lang.language),
            pct = lang.share_percent
        );
    }

    // Weekly activity sparkline bars (20 weeks) inside x=480..788, y=96..170
    let max_week = report
        .weekly_activity
        .iter()
        .map(|w| w.commits)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut spark_bars = String::new();
    for (i, w) in report.weekly_activity.iter().enumerate() {
        let bh = ((w.commits as f64 / max_week as f64) * 58.0).max(3.0);
        let x = 486.0 + (i as f64 * 15.0);
        let y = 166.0 - bh;
        let fill = if w.commits == 0 { "#21262d" } else { "#3fb950" };
        let _ = write!(
            spark_bars,
            r##"<rect x="{x:.1}" y="{y:.1}" width="10" height="{bh:.1}" rx="2" fill="{fill}"/>"##
        );
    }

    // Top 3 hotspots rows
    let mut hotspot_rows = String::new();
    for (i, h) in report.hotspots.iter().take(3).enumerate() {
        let y = 315 + (i * 20);
        let short_path = truncate_middle(&h.path, 46);
        let _ = write!(
            hotspot_rows,
            r##"<text x="32" y="{y}" class="mono">{path}</text><text x="450" y="{y}" class="muted">{commits} commits · {lines} LOC</text><text x="788" y="{y}" text-anchor="end" class="warn">risk {risk:.0}</text>"##,
            path = xml_escape(&short_path),
            commits = h.commits,
            lines = h.lines,
            risk = h.risk_score
        );
    }
    if report.hotspots.is_empty() {
        hotspot_rows.push_str(
            r##"<text x="32" y="318" class="muted">No commit hotspots recorded yet.</text>"##,
        );
    }

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="GitPulse report for {repo}">
  <style>
    .bg {{ fill: #0d1117; stroke: #30363d; stroke-width: 1.5; }}
    .card {{ fill: #161b22; stroke: #30363d; stroke-width: 1; }}
    .title {{ font: 700 20px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: #f0f6fc; }}
    .sub {{ font: 400 13px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: #8b949e; }}
    .stat-val {{ font: 700 22px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: #f0f6fc; }}
    .stat-lbl {{ font: 600 11px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: #8b949e; text-transform: uppercase; letter-spacing: 0.6px; }}
    .section {{ font: 700 12px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: #58a6ff; text-transform: uppercase; letter-spacing: 0.8px; }}
    .muted {{ font: 400 12px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: #8b949e; }}
    .mono {{ font: 500 12px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; fill: #c9d1d9; }}
    .warn {{ font: 600 12px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; fill: #d29922; }}
    .grade {{ font: 800 26px -apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif; fill: {grade_color}; }}
  </style>

  <rect x="1" y="1" width="{w2}" height="{h2}" rx="12" class="bg"/>

  <!-- Header -->
  <text x="32" y="40" class="title">{repo}  ·  GitPulse Intelligence</text>
  <text x="32" y="61" class="sub">branch: {branch}  •  {files} files  •  {loc} LOC  •  scanned in {ms} ms</text>

  <!-- Health Grade Badge -->
  <rect x="664" y="20" width="124" height="54" rx="10" class="card"/>
  <text x="684" y="42" class="stat-lbl">Health</text>
  <text x="684" y="64" class="muted">{score}/100</text>
  <text x="762" y="57" text-anchor="middle" class="grade">{grade}</text>

  <!-- KPI Tiles -->
  <rect x="32" y="88" width="136" height="86" rx="8" class="card"/>
  <text x="48" y="114" class="stat-lbl">Commits</text>
  <text x="48" y="148" class="stat-val">{commits}</text>

  <rect x="180" y="88" width="136" height="86" rx="8" class="card"/>
  <text x="196" y="114" class="stat-lbl">Bus Factor</text>
  <text x="196" y="148" class="stat-val">{bf50} / {bf80}</text>

  <rect x="328" y="88" width="136" height="86" rx="8" class="card"/>
  <text x="344" y="114" class="stat-lbl">Authors</text>
  <text x="344" y="148" class="stat-val">{authors}</text>

  <!-- 20-Week Pulse Card -->
  <rect x="476" y="88" width="312" height="86" rx="8" class="card"/>
  <text x="488" y="106" class="stat-lbl">20-Week Commit Pulse</text>
  {spark_bars}

  <!-- Languages -->
  <text x="32" y="208" class="section">Language Distribution</text>
  <rect x="32" y="220" width="756" height="10" rx="2" fill="#21262d"/>
  {lang_bar}
  {lang_legend}

  <!-- Top Hotspots -->
  <text x="32" y="294" class="section">Top Churn × Complexity Hotspots</text>
  {hotspot_rows}

  <text x="788" y="374" text-anchor="end" class="muted">Generated by gitpulse</text>
</svg>
"##,
        width = width,
        height = height,
        w2 = width - 2,
        h2 = height - 2,
        repo = xml_escape(&report.repo_name),
        branch = xml_escape(&report.branch),
        files = report.summary.total_files,
        loc = format_compact(report.summary.total_code_lines as u64),
        ms = report.analysis_ms,
        grade_color = grade_color,
        score = report.health.overall,
        grade = xml_escape(&report.health.grade),
        commits = format_compact(report.summary.total_commits as u64),
        bf50 = report.bus_factor.global_bus_factor_50,
        bf80 = report.bus_factor.global_bus_factor_80,
        authors = report.summary.contributor_count,
        spark_bars = spark_bars,
        lang_bar = lang_bar,
        lang_legend = lang_legend,
        hotspot_rows = hotspot_rows,
    )
}

fn format_compact(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 6 {
        return s.to_string();
    }
    let head = (max_chars - 3) / 2;
    let tail = max_chars - 3 - head;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}...{end}")
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        BusFactorReport, CommitTypeBreakdown, HealthScore, LanguageStat, RepoSummary,
    };
    use chrono::Utc;

    #[test]
    fn renders_valid_escaped_svg_card() {
        let report = RepoReport {
            repo_name: "my<repo>&1".into(),
            repo_path: ".".into(),
            branch: "main".into(),
            remote_url: None,
            generated_at: Utc::now(),
            analysis_ms: 12,
            summary: RepoSummary {
                total_commits: 42,
                active_days: 10,
                current_streak_days: 2,
                longest_streak_days: 5,
                contributor_count: 3,
                total_files: 18,
                total_code_lines: 2400,
                total_comment_lines: 180,
                total_blank_lines: 220,
                total_bytes: 88_000,
                total_insertions: 3000,
                total_deletions: 600,
                first_commit_at: None,
                last_commit_at: None,
                branch_count: 2,
                tag_count: 1,
            },
            health: HealthScore {
                overall: 91,
                grade: "A+".into(),
                bus_factor_score: 85,
                activity_score: 95,
                hygiene_score: 100,
                modularity_score: 88,
                findings: vec![],
            },
            hotspots: vec![],
            contributors: vec![],
            bus_factor: BusFactorReport {
                global_bus_factor_50: 2,
                global_bus_factor_80: 3,
                top_contributor_share: 48.0,
                modules: vec![],
            },
            languages: vec![LanguageStat {
                language: "Rust".into(),
                color: "#dea584".into(),
                files: 14,
                code_lines: 2100,
                comment_lines: 160,
                blank_lines: 200,
                bytes: 72000,
                share_percent: 87.5,
            }],
            large_blobs: vec![],
            weekly_activity: vec![],
            commit_types: CommitTypeBreakdown::default(),
            hourly_distribution: [0; 24],
        };

        let svg = render_repo_card_svg(&report);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("my&lt;repo&gt;&amp;1"));
        assert!(svg.contains("A+"));
        assert!(svg.contains("</svg>"));
    }
}
