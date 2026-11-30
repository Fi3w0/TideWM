# Contributing to TideWM

TideWM is a solo/free-time project, and the gates are open. Issues, forks, and pull requests are all genuinely welcome, not just tolerated — bug reports and hardware/driver testing especially, since real-hardware coverage is the thing a solo maintainer can least scale alone. These are the ground rules.

Contributions follow the license of the component being changed: GPL-3.0-or-later
for TideWM software and its bundled Wave engine, CC BY-SA 4.0 for the icon
(CC BY-NC-SA 4.0 for the faithful 4k logo),
and the existing OFL terms for the bundled font. See [LICENSING.md](LICENSING.md)
for scope and the separately published Scorium project's own terms.

## Getting Started

1. Fork and clone the repo.
2. Install a Rust stable toolchain, 1.88 or newer (`rustup default stable`) plus `rust-src`, `clippy`, `rustfmt`. See TECHNICAL_REPORT.md's "Building" section for how the MSRV was verified.
3. Make sure your system has `pkg-config` and the native libs TECHNICAL_REPORT.md's "Building" section lists, mapped to the exact Smithay features TideWM enables.

## Build

```bash
cargo build --release --locked   # what CI and releases actually build
cargo run --locked                # runs nested inside your current session
```

`--locked` keeps everyone building against the exact versions in the committed `Cargo.lock` -- don't `cargo update` as a side effect of an unrelated PR.

## Development Workflow

- Open an issue or start a [Discussion](https://github.com/Fi3w0/TideWM/discussions) before starting anything non-trivial. Saves everyone a rewrite. For quick back-and-forth, [Discord](https://discord.gg/ZhkxA83cKk) is the main place to reach me.
- Keep PRs focused. One feature or fix per PR, not a grab-bag.
- Run `cargo fmt` and `cargo clippy` before pushing; CI will reject anything that fails either.

## Code Conventions

- **Match the surrounding module's style** rather than introducing a new pattern for the same problem.
- **No AI co-author trailers on commits. Author must be a human.** Use AI tools if you want, but you own and understand every line you submit.
- **Small, focused commits.** One logical change per commit, with a conventional prefix and an imperative subject: `feat: add …`, `fix: keep …`, `docs: …`. Add a short body explaining *why* when the diff doesn't make it obvious.
- **Mind the RAM budget.** 2GB is the absolute ceiling -- a tripwire for runaway feature growth, not a resting point; real usage is far below it (~50MB PSS plain tiling and ~60-70MB with the full water stack on AMD, ~100MB on NVIDIA where a third is the driver's own mappings). Avoid per-frame allocations, unbounded caches, or dependencies that drag in a large runtime for a small feature. When actually measuring, use a `--release` build and PSS (`grep Pss /proc/<pid>/smaps_rollup`), not a debug build's raw RSS -- a debug binary and its shared driver stack can dwarf the real marginal cost of a change.
- **No `unsafe` without a comment justifying it** and, ideally, a narrower safe wrapper around it.

## Testing

- `cargo test` for anything with unit-testable logic.
- For compositor behavior, describe how you manually verified it (nested run, specific client tested against) in the PR description — a lot of Wayland behavior can't be unit tested meaningfully.

## Pull Requests

- Describe *what* changed and *why*, not just a restatement of the diff.
- Note any RAM/perf impact if the change touches rendering, animation, or anything per-frame.
- Update the docs the change touches: a short line in `CHANGELOG.md`, the full detail in `DEV_CHANGELOG.md`, and `README.md` / `TECHNICAL_REPORT.md` / `DOCUMENTATION.md` when features, build steps or config change. See [SECURITY.md](SECURITY.md) instead if it's a security-relevant change.
