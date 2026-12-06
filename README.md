# ⚡ GitPulse

**Blazing-fast Git repository intelligence, code churn hotspot profiler, bus-factor analyzer, and shareable SVG health card generator — written in Rust.**

[![CI](https://github.com/YashrajMiyatra/gitpulse/actions/workflows/ci.yml/badge.svg)](https://github.com/YashrajMiyatra/gitpulse/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/YashrajMiyatra/gitpulse?color=3fb950)](https://github.com/YashrajMiyatra/gitpulse/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-58a6ff.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org/)

> Built to answer the questions `git log` hides: *Which files break most often? What happens if one maintainer leaves? What giant binary from 2 years ago is bloating every `git clone`?*

<p align="center">
  <img src="./docs/gitpulse-card.svg" alt="GitPulse Repository Intelligence Card" width="760" />
</p>

---

## ✨ Features

- **🔥 Churn × Complexity Hotspots** — Ranks files by `commits × ln(1 + churn) × ln(1 + LOC)` to pinpoint bug-prone modules before they cause outages.
- **🚌 Bus Factor & Module Ownership** — Computes global `50%` / `80%` bus factors and per-directory ownership concentration.
- **📦 Historical Bloat Audit** — Streams `git rev-list --objects --all` into `git cat-file --batch-check` to uncover oversized historical blobs hurting clone speeds.
- **📊 Parallel Language & LOC Scanner** — Uses `rayon` + `ignore` (`.gitignore`-aware) to classify code, comment, and blank lines across languages in milliseconds.
- **🎨 Shareable Dark-Mode SVG Cards** — Exports a self-contained `gitpulse-card.svg` (Health Grade `S`–`C`, 20-week commit sparkline, language bar, and top hotspots) ready for any GitHub `README.md`.
- **🖥️ Interactive `ratatui` TUI** — 5-tab terminal dashboard (`Overview`, `Hotspots`, `Contributors`, `Languages`, `Bloat`) with Vim keybindings and instant `s` (SVG) / `e` (JSON) export.
- **🚦 CI Health Gates & JSON Output** — Fail CI builds automatically with `--fail-on-bus-factor` and `--max-blob-mb`.

---

## 🚀 Installation

### Prebuilt Binaries

Download precompiled archives for **Linux (`x86_64`)**, **macOS (`aarch64`)**, and **Windows (`x86_64`)** from [GitHub Releases](https://github.com/YashrajMiyatra/gitpulse/releases/latest).

### From Source (Cargo)

```bash
cargo install --git https://github.com/YashrajMiyatra/gitpulse
```

### Local Build

```bash
git clone https://github.com/YashrajMiyatra/gitpulse.git
cd gitpulse
cargo build --release
```

---

## 🛠️ Usage

```bash
# Launch the interactive 5-tab TUI dashboard in the current repository
gitpulse

# Print full terminal intelligence report
gitpulse analyze

# Analyze a specific repo over the last 6 months and export JSON
gitpulse analyze --path /path/to/repo --since "6 months ago" --json --out report.json

# Generate a shareable SVG health card for your README
gitpulse svg --out gitpulse-card.svg

# Inspect top code churn hotspots or historical blob bloat
gitpulse hotspots
gitpulse bloat --min-blob-kb 250

# Enforce repository health gates in CI
gitpulse analyze --fail-on-bus-factor 1 --max-blob-mb 10
```

### TUI Keybindings

| Key | Action |
| :--- | :--- |
| `1` – `5` / `Tab` / `h` `l` | Switch tabs (`Overview`, `Hotspots`, `Contributors`, `Languages`, `Bloat`) |
| `j` / `k` / `↑` / `↓` | Scroll table selection |
| `s` | Export `gitpulse-card.svg` to repository root |
| `e` | Export `gitpulse-report.json` to repository root |
| `q` / `Esc` | Quit |

---

## 🏗️ Architecture

```text
gitpulse/
├── src/
│   ├── git.rs         # Streaming `git log --numstat` & `rev-list | cat-file` pipe parser
│   ├── languages.rs   # Parallel `.gitignore`-aware LOC & language scanner (rayon + ignore)
│   ├── analyzer.rs    # Churn hotspots, bus factor, streaks, weekly pulse & health grading
│   ├── svg.rs         # Self-contained GitHub-dark SVG health card renderer
│   ├── tui.rs         # Interactive 5-tab ratatui + crossterm dashboard
│   ├── output.rs      # Terminal tables, JSON export & CI gate evaluation
│   └── cli.rs         # Clap v4 CLI subcommands & flags
├── tests/             # End-to-end integration tests with real temporary Git repos
└── benches/           # Criterion throughput benchmarks
```

---

## 🧪 Testing & Benchmarks

```bash
# Run unit and integration tests
cargo test

# Run Criterion parser benchmarks
cargo bench
```

Measured Criterion throughput (`analyzer_bench`, Windows x86_64 release profile):

| Benchmark | Sample Mean | Throughput |
| :--- | :---: | :--- |
| `parse_2000_commits` (2,000 commits / 4,000 file deltas) | **`1.00 ms`** | ~2,000,000 commits/s |

---

## 📄 License

MIT © [Yashraj Miyatra](https://github.com/YashrajMiyatra)
