use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use ignore::WalkBuilder;
use rayon::prelude::*;

use crate::model::LanguageStat;

/// Aggregate workspace scan containing per-language totals and per-file line counts.
#[derive(Debug, Clone)]
pub struct WorkspaceScan {
    pub languages: Vec<LanguageStat>,
    pub file_lines: HashMap<String, usize>,
    pub total_files: usize,
    pub total_code_lines: usize,
    pub total_comment_lines: usize,
    pub total_blank_lines: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
struct LangSpec {
    name: &'static str,
    color: &'static str,
    line_comment: Option<&'static str>,
}

struct FileSample {
    rel_path: String,
    lang: &'static str,
    color: &'static str,
    code_lines: usize,
    comment_lines: usize,
    blank_lines: usize,
    total_lines: usize,
    bytes: u64,
}

/// Scans non-ignored repository files in parallel to compute language stats and LOC.
pub fn scan_workspace(root: &Path) -> WorkspaceScan {
    let files: Vec<_> = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(|e| e.file_name() != ".git")
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|ft| ft.is_file()))
        .map(|e| e.into_path())
        .collect();

    let samples: Vec<FileSample> = files
        .par_iter()
        .filter_map(|path| inspect_file(root, path))
        .collect();

    let mut file_lines = HashMap::with_capacity(samples.len());
    let mut lang_acc: HashMap<&'static str, (&'static str, usize, usize, usize, usize, u64)> =
        HashMap::new();
    let mut total_files = 0usize;
    let mut total_code = 0usize;
    let mut total_comment = 0usize;
    let mut total_blank = 0usize;
    let mut total_bytes = 0u64;

    for s in samples {
        total_files += 1;
        total_code += s.code_lines;
        total_comment += s.comment_lines;
        total_blank += s.blank_lines;
        total_bytes += s.bytes;
        file_lines.insert(s.rel_path, s.total_lines);

        let entry = lang_acc.entry(s.lang).or_insert((s.color, 0, 0, 0, 0, 0));
        entry.1 += 1;
        entry.2 += s.code_lines;
        entry.3 += s.comment_lines;
        entry.4 += s.blank_lines;
        entry.5 += s.bytes;
    }

    let denom = total_code.max(1) as f64;
    let mut languages: Vec<LanguageStat> = lang_acc
        .into_iter()
        .map(
            |(language, (color, files, code_lines, comment_lines, blank_lines, bytes))| {
                LanguageStat {
                    language: language.to_string(),
                    color: color.to_string(),
                    files,
                    code_lines,
                    comment_lines,
                    blank_lines,
                    bytes,
                    share_percent: (code_lines as f64 / denom) * 100.0,
                }
            },
        )
        .collect();

    languages.sort_by(|a, b| b.code_lines.cmp(&a.code_lines).then(b.bytes.cmp(&a.bytes)));

    WorkspaceScan {
        languages,
        file_lines,
        total_files,
        total_code_lines: total_code,
        total_comment_lines: total_comment,
        total_blank_lines: total_blank,
        total_bytes,
    }
}

fn inspect_file(root: &Path, path: &Path) -> Option<FileSample> {
    let metadata = path.metadata().ok()?;
    let bytes = metadata.len();
    let rel_path = path
        .strip_prefix(root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");

    let spec = detect_language(path)?;
    // Skip very large generated files (> 4 MiB) during line counting.
    if bytes > 4 * 1024 * 1024 {
        return Some(FileSample {
            rel_path,
            lang: spec.name,
            color: spec.color,
            code_lines: 0,
            comment_lines: 0,
            blank_lines: 0,
            total_lines: 0,
            bytes,
        });
    }

    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut buf = Vec::new();
    let mut code_lines = 0usize;
    let mut comment_lines = 0usize;
    let mut blank_lines = 0usize;

    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf).ok()?;
        if n == 0 {
            break;
        }
        // Heuristic binary check: NUL byte indicates binary asset.
        if buf.contains(&0) {
            return None;
        }
        let line = String::from_utf8_lossy(&buf);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blank_lines += 1;
        } else if spec
            .line_comment
            .is_some_and(|pfx| trimmed.starts_with(pfx))
        {
            comment_lines += 1;
        } else {
            code_lines += 1;
        }
    }

    Some(FileSample {
        rel_path,
        lang: spec.name,
        color: spec.color,
        code_lines,
        comment_lines,
        blank_lines,
        total_lines: code_lines + comment_lines + blank_lines,
        bytes,
    })
}

fn detect_language(path: &Path) -> Option<LangSpec> {
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if file_name == "dockerfile" {
        return Some(LangSpec {
            name: "Dockerfile",
            color: "#384d54",
            line_comment: Some("#"),
        });
    }
    if file_name == "makefile" {
        return Some(LangSpec {
            name: "Makefile",
            color: "#427819",
            line_comment: Some("#"),
        });
    }

    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())?;

    let spec = match ext.as_str() {
        "rs" => LangSpec {
            name: "Rust",
            color: "#dea584",
            line_comment: Some("//"),
        },
        "py" => LangSpec {
            name: "Python",
            color: "#3572A5",
            line_comment: Some("#"),
        },
        "ts" | "mts" | "cts" => LangSpec {
            name: "TypeScript",
            color: "#3178c6",
            line_comment: Some("//"),
        },
        "tsx" => LangSpec {
            name: "TSX",
            color: "#3178c6",
            line_comment: Some("//"),
        },
        "js" | "mjs" | "cjs" => LangSpec {
            name: "JavaScript",
            color: "#f1e05a",
            line_comment: Some("//"),
        },
        "jsx" => LangSpec {
            name: "JSX",
            color: "#f1e05a",
            line_comment: Some("//"),
        },
        "go" => LangSpec {
            name: "Go",
            color: "#00ADD8",
            line_comment: Some("//"),
        },
        "c" | "h" => LangSpec {
            name: "C",
            color: "#555555",
            line_comment: Some("//"),
        },
        "cpp" | "cc" | "cxx" | "hpp" => LangSpec {
            name: "C++",
            color: "#f34b7d",
            line_comment: Some("//"),
        },
        "java" => LangSpec {
            name: "Java",
            color: "#b07219",
            line_comment: Some("//"),
        },
        "kt" | "kts" => LangSpec {
            name: "Kotlin",
            color: "#A97BFF",
            line_comment: Some("//"),
        },
        "zig" => LangSpec {
            name: "Zig",
            color: "#ec915c",
            line_comment: Some("//"),
        },
        "php" => LangSpec {
            name: "PHP",
            color: "#4F5D95",
            line_comment: Some("//"),
        },
        "rb" => LangSpec {
            name: "Ruby",
            color: "#701516",
            line_comment: Some("#"),
        },
        "sql" => LangSpec {
            name: "SQL",
            color: "#e38c00",
            line_comment: Some("--"),
        },
        "sh" | "bash" | "zsh" => LangSpec {
            name: "Shell",
            color: "#89e051",
            line_comment: Some("#"),
        },
        "ps1" => LangSpec {
            name: "PowerShell",
            color: "#012456",
            line_comment: Some("#"),
        },
        "html" | "htm" => LangSpec {
            name: "HTML",
            color: "#e34c26",
            line_comment: None,
        },
        "css" | "scss" => LangSpec {
            name: "CSS",
            color: "#563d7c",
            line_comment: None,
        },
        "json" => LangSpec {
            name: "JSON",
            color: "#292929",
            line_comment: None,
        },
        "toml" => LangSpec {
            name: "TOML",
            color: "#9c4221",
            line_comment: Some("#"),
        },
        "yml" | "yaml" => LangSpec {
            name: "YAML",
            color: "#cb171e",
            line_comment: Some("#"),
        },
        "md" | "mdx" => LangSpec {
            name: "Markdown",
            color: "#083fa1",
            line_comment: None,
        },
        _ => return None,
    };
    Some(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_common_languages() {
        assert_eq!(
            detect_language(Path::new("src/main.rs")).unwrap().name,
            "Rust"
        );
        assert_eq!(
            detect_language(Path::new("Dockerfile")).unwrap().name,
            "Dockerfile"
        );
        assert!(detect_language(Path::new("image.png")).is_none());
    }
}
