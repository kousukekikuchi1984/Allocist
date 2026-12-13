# Release readiness record (issue #11)

Status: **pending independent human review** (see the final section).
No tag, release publication or deployment is part of this record.

## Verification scope

Every suite below runs in GitHub Actions (`.github/workflows/ci.yml`,
least-privilege `contents: read`, no credentials beyond the runner
token, no agent or provider access) and can be reproduced locally with
the same commands from the repository root.

| Area | Command | What it proves |
| --- | --- | --- |
| Format / lint | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` | Style and zero-warning lint gate |
| Rust library | `cargo test` | Validation (36), composition (12), eligibility (16), routing (12), CLI (8), doctest (1) |
| MSRV | `cargo test` on Rust 1.70 (`msrv` job) | Declared `rust-version = "1.70"` actually builds and passes |
| Frozen examples via real CLI | release binary + `verification/oracle/compare.py` against each published decision in both modes (file-vs-file and oracle-vs-actual), plus a byte comparison (`cmp`) against the canonically re-serialized expected document (sorted keys, compact separators, single LF) | Production output semantically matches the frozen decisions and the oracle, and is byte-identical to the canonical form |
| Frozen invalid examples via real CLI | exact exit code 2 plus `compare.py` against each published invalid document | Invalid input is never turned into a decision |
| Deliberate-error detection | tampered `resource` in CLI output must fail comparison with exit 1 specifically (not merely non-zero) | The comparison harness detects wrong results, it does not rubber-stamp |
| Replay determinism | `TZ=Pacific/Kiritimati` vs `TZ=America/New_York` byte comparison (`cmp`) on the selected example | Output bytes for that example do not depend on timezone; the general no-clock claim rests on the source audit below |
| Independent oracle (issue #9) | `python3 verification/oracle/run_tests.py` (31 tests) | Golden cases, 11,200-combination exhaustion, 600 seeded catalogs, permutations, monotonicity; oracle itself tested against hand-written expectations |
| Host handoff (issue #10) | `python3 verification/host-handoff/run_tests.py` (6 tests, 37 fixture cases) | Admission/revalidation, competing selections, receipt classification, scoped usage, reconciliation, independent acceptance — simulated offline |

The oracle-harness steps in CI are the same commands documented in
`verification/oracle/README.md`; the deliberate-error step exists so a
green CI cannot be produced by a comparison that always passes.

## Dependency and side-effect review

- **Dependencies:** the crate has **zero runtime and dev
  dependencies** (`[dependencies]` is empty; `Cargo.lock` contains
  only the `allocist` package itself). The Python verification suites
  use only the standard library. Nothing is vendored.
- **Side-effect audit of `src/`** (grep for time, environment, file,
  network, process and randomness APIs): the library contains no
  clock reads (`std::time`/`SystemTime`/`Instant` absent), no
  environment access, no filesystem or network I/O, no subprocesses,
  threads, sleeps or randomness. The only matches are a `std::fs::read`
  inside a documentation example and, in the binary only,
  `std::env::args_os().len()` (argument *count*, used to reject
  unexpected arguments) and `std::process::ExitCode`. The CLI reads
  stdin and writes stdout only; it cannot dispatch, persist, retry or
  fall back, and there is no implicit routing clock anywhere.
- **Authority boundary:** a `Selected` decision is a recommendation
  with an exact binding; it grants no execution authority. Host
  admission, capacity reservation, execution and independent
  acceptance remain outside this repository, as traced in
  `verification/host-handoff/README.md`. Simulated host fixtures are
  explicitly distinguished from production evidence there.

## Compatibility

- Wire contract frozen: schema `0.1`, algorithm `1`. No contract file
  was modified by the implementation issues (#4-#8).
- Rust API additions are additive (`validate_input`, composition,
  classification, `route`, `RoutingDecision::to_canonical_json`).
  `CandidateEvaluation` gained `recheck_hint` in #6; construction is
  through classification, so downstream (#7/#8) code in this
  repository already accounts for it.
- Declared MSRV is Rust 1.70 (edition 2021), exercised by the `msrv`
  CI job; stable Rust is exercised by the main job.
- Python verification requires only a standard Python 3 (developed
  and run locally on 3.14; CI uses 3.12). No third-party packages.

## Remaining risks and limitations

- Shape validation is implemented directly against the frozen
  schemas, not by a general JSON Schema engine; equivalence rests on
  the frozen examples, boundary/adversarial tests and the oracle's
  independent schema-subset checker, not on a meta-schema proof.
- No fuzzing corpus beyond the adversarial cases in the test suites.
- The independent oracle supports catalogs of 0-3 resources by
  design; larger catalogs are covered by the Rust property-style and
  boundary tests (including the 256-candidate limit), not by oracle
  enumeration.
- Host-handoff fixtures model decision points with synthetic evidence;
  they are not parses of real Delegist reports and prove nothing
  about live adapter behaviour beyond the pinned revisions recorded
  in `verification/host-handoff/README.md`.
- CI runs on `ubuntu-latest` with stable Rust and the declared MSRV;
  other platforms (macOS/Windows) and older Python versions are not
  gated. Workflow actions are referenced by major-version tags
  (`@v4`/`@v5`) and the stable toolchain floats; a new clippy lint
  on stable already required one fix during this PR's CI tuning.

## Independent review

This record does **not** claim independent review. Before merge, an
independent reviewer (not the author of #4-#8/#11) should confirm:

1. The CI workflow permissions, triggers and steps above match this
   record, and the PR's checks are green on the final head.
2. The dependency/side-effect audit by reading `src/` directly
   (especially `src/main.rs` and `src/routing.rs` for hidden I/O,
   clock or environment use).
3. Spot-check that golden expectations in `tests/` and
   `verification/oracle/test_oracle.py` follow
   `contracts/v0.1/README.md` and `docs/policy.md` rather than the
   implementation's current output, including the reason-attribution
   and recheck-hint rules.
4. Confirm no release/tag/deploy side effects are introduced by the
   workflow, and that remaining risks above are accepted or recorded.

Review evidence (reviewer, date, verdict, comments) should be linked
from the PR before merging. Until then this issue stays open by
design.
