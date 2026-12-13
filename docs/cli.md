# Offline JSON replay (issue #8)

The `allocist` binary is a thin adapter over the library: it reads one
bounded Allocist 0.1 snapshot from standard input, validates the raw
bytes with `validate_input`, routes valid snapshots with `route`, and
writes exactly one canonical JSON document to standard output. It
performs no discovery, dispatch, provider access, persistence or
logging, and it contains no routing logic of its own.

## Build and run

```sh
cargo build --release
./target/release/allocist < contracts/v0.1/examples/selected.input.json
```

Or without building first:

```sh
cargo run --release --quiet < contracts/v0.1/examples/deferred.input.json
```

## Input and output

- Input is a single UTF-8 JSON document on stdin, at most 1,048,576
  bytes including whitespace. Reading stops as soon as the limit is
  exceeded, and the oversized input is reported to the validator,
  which answers `SIZE`. Raw bytes are passed to the validator
  unchanged, so duplicate keys, fraction/exponent number tokens and
  invalid UTF-8 are detected by the contract validator itself, never
  hidden by a pre-parse.
- Output is one canonical document: a decision
  (`contracts/v0.1/decision.schema.json`) or, for invalid input, an
  invalid-input result (`contracts/v0.1/invalid.schema.json`).
  Object keys are sorted by ASCII bytes, integers use minimal
  decimal form, there is no whitespace outside strings, and the
  document ends with exactly one LF. Decisions are never truncated.
- Error documents contain only safe JSON Pointer paths and codes:
  invalid values, unknown key names, prompts and credentials are
  never echoed. Standard error stays empty in normal operation.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | A decision was emitted (Selected, Deferred or Rejected). |
| `2` | Invalid input: the emitted document is the invalid-input result. Also used when unexpected CLI arguments are supplied (the documented invocation takes none). |
| `1` | I/O failure reading stdin or writing stdout; no document is emitted. |

Examples:

```sh
# Selected (exit 0)
./target/release/allocist < contracts/v0.1/examples/selected.input.json

# Deferred with recheck_at 105 (exit 0)
./target/release/allocist < contracts/v0.1/examples/deferred.input.json

# Invalid: evaluated_at has the wrong type; prints
# {"errors":[{"code":"SHAPE","path":"/evaluated_at"}],"schema_version":"0.1"}
# and exits 2
./target/release/allocist < contracts/v0.1/examples/wrong-type.input.json; echo $?
```

## Determinism and verification

Output depends only on the input bytes: no clock, timezone,
environment or external state is consulted. `tests/cli.rs` drives the
real binary for the three valid and two invalid frozen examples, the
exact 1 MiB boundary and one byte over, nested duplicate keys,
invalid UTF-8, truncated input, multiple concatenated documents,
secret-bearing invalid input, and byte-identical output under
different `TZ` settings. Independent-oracle agreement is checked with
the harness from issue #9:

```sh
./target/release/allocist < contracts/v0.1/examples/selected.input.json > /tmp/actual.decision.json
python3 verification/oracle/compare.py --input contracts/v0.1/examples/selected.input.json --expected /tmp/actual.decision.json
```

## Limitations

- One snapshot per invocation; there is no streaming, batching or
  daemon mode.
- Admission, reservation and execution remain the host's job; a
  Selected decision grants no authority to run anything.
