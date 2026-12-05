use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gitpulse::git::parse_git_log_lines;

fn synthetic_log(commits: usize) -> Vec<String> {
    let mut lines = Vec::with_capacity(commits * 4);
    for i in 0..commits {
        lines.push(format!(
            "@@@{i:040x}\0Author {}\0dev{}@example.com\0{}\0feat: change #{i}",
            i % 8,
            i % 8,
            1_700_000_000 + (i as i64 * 600)
        ));
        lines.push(format!(
            "{}\t{}\tsrc/mod_{}.rs",
            (i % 50) + 1,
            i % 15,
            i % 20
        ));
        lines.push(format!("{}\t{}\tsrc/lib.rs", (i % 10) + 1, i % 4));
        lines.push(String::new());
    }
    lines
}

fn bench_log_parser(c: &mut Criterion) {
    let payload = synthetic_log(2_000);
    c.bench_function("parse_2000_commits", |b| {
        b.iter(|| {
            let parsed = parse_git_log_lines(black_box(payload.iter().cloned()));
            black_box(parsed.len())
        })
    });
}

criterion_group!(benches, bench_log_parser);
criterion_main!(benches);
