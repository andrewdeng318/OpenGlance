---
name: rust-quality
description: Implement or review Rust changes in OpenGlance, especially ownership, error paths, APIs, serde, Cargo and Clippy. Use for src-tauri Rust changes; use rust-audio-runtime for realtime audio and cancellation.
---

# Rust quality

Start with the actual Cargo manifest, pinned lockfile, affected tests and current diff. Follow the repository's Rust edition and MSRV; do not upgrade crates or the toolchain merely to satisfy an example.

- Model states and errors explicitly; prefer `Result`, `Option`, enums and small typed interfaces over sentinel strings, silent fallback or panics. Never log credentials or transcript content.
- Fix ownership at its source: choose who owns the data and borrow when feasible. Avoid blanket clones, unnecessary `Arc<Mutex<_>>` or lifetime widening simply to silence the compiler.
- Review each `unsafe` or FFI change against actual platform contracts; document invariants and keep the unsafe boundary narrow. Don't add blanket lint suppressions or rewrite unrelated modules.
- Inherit BeautifulRust's prioritized review approach: correctness and safety first, error behavior next, API design and idiom after that. Report must-fix/should-fix/consider, file and line, rule or lint, consequence, smallest correction, and what is already good. Only flag a confirmed failure as a must-fix; keep style outside a bug-fix diff. Treat OpenGlance as an application, not a public general-purpose library.
- Check external-input panic paths and FFI preconditions explicitly. Prefer documented `// SAFETY:` contracts for allocation/free pairing, lifetimes and non-null/NUL-terminated inputs. Lint suppression must be narrow and justified; where appropriate use `#[expect(clippy::..., reason = "...")]` so stale suppressions are visible.
- Baseline the relevant local gates. Use `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --offline --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` when the toolchain and cache permit, and `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib` (or scoped tests). On existing Rust code, record the baseline and avoid introducing new diagnostics. If formatting or lint debt already exists, check the changed surface and do not mass-reformat or hide failures; propose focused cleanup separately. The adoption baseline is in [the project evidence](../../../docs/engineering-kit/adoption-20270101.md). If dependencies are absent, report the failed/offline check rather than fetching automatically or claiming success.
- For a bug, prefer a regression that fails before the minimal fix and passes after it. Never rewrite existing user changes or run heavyweight native builds at every edit.

References: [BeautifulRust writing guide](https://github.com/morganlinton/BeautifulRust/blob/355776404b0a115df476401f86e3cbe2bc9cd15d/skills/rust-best-practices/SKILL.md), [review guide](https://github.com/morganlinton/BeautifulRust/blob/355776404b0a115df476401f86e3cbe2bc9cd15d/skills/rust-review/SKILL.md), [lint profile](https://github.com/morganlinton/BeautifulRust/blob/355776404b0a115df476401f86e3cbe2bc9cd15d/lints/lints.toml), [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/), [Clippy](https://doc.rust-lang.org/clippy/). Use these as guidance, not a replacement lint config.
