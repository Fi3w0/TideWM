# AI-assisted development in TideWM

TideWM makes extensive use of AI during development, primarily through coding agents powered by large language models (LLMs). They write a large part of the code and help with research, debugging, tests, and documentation, leaving more time for designing features, testing the compositor, and improving what already exists.

| Coding agents help with | Humans decide and verify |
| --- | --- |
| Implementation and protocol plumbing | Architecture and module boundaries |
| Research, debugging, and refactors | Feature design, behaviour, and visuals |
| Unit tests and documentation | Real-hardware testing and final sign-off |

## Architecture

Architecture is a human responsibility. LLMs can suggest designs and coding agents can implement them, but a person needs to understand how those decisions affect the rest of the project and its future development.

> [!IMPORTANT]
> A feature working as requested is not enough. It must fit the existing architecture, avoid duplicating code, and respect module boundaries. Unnecessary abstractions, hardcoded behaviour, and rewrites of working systems create maintenance debt that someone will have to pay later.
>
> An agent should not introduce a new architectural pattern, dependency, or abstraction simply because it makes the current task easier. Consider how the implementation will affect future development and the codebase as a whole.

The main maintainer focuses on architecture and hands-on testing rather than reading every line of Rust. Automated tests, architecture audits (`archcheck.json`), Clippy, and `--release` builds help catch problems early.

## Features and visuals

LLMs can come up with hundreds of features that sound useful on paper. Before adding one, check three things:
- Does it solve a real problem?
- Would anyone actually use it?
- Is it worth maintaining? *(Optional features still add complexity to the codebase.)*

Features should justify their resource consumption and maintenance cost. Efficiency should come from optimization rather than sacrificing useful functionality.

Feature design, behaviour, and visuals need human judgment. Even strong models cannot replace looking at the compositor, interacting with it, and testing it on real hardware. A passing test does not tell you whether an animation feels right or a workflow is frustrating.

## When not to use AI

> [!TIP]
> Use AI where it helps. Do simpler tasks by hand when that takes less effort, and write code yourself when you want to understand a system. Never delegate final design decisions or acceptance of changes to an agent.

## Contributions

Anyone can contribute to TideWM, with or without AI assistance. The same standards apply to both: contributors are responsible for understanding their changes, testing them, and addressing any problems they introduce.

See [CONTRIBUTING.md](CONTRIBUTING.md) for commit, build, and PR guidelines, and [TECHNICAL_REPORT.md](TECHNICAL_REPORT.md) for current hardware test coverage.
