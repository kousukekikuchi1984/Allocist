"""File-based canonical comparison for future production (#7/#8) output.

Modes:
  compare.py EXPECTED ACTUAL
      Compare two JSON documents canonically (sorted keys, compact).
  compare.py --input SNAPSHOT --expected DECISION [--actual FILE]
      Run this independent oracle on SNAPSHOT and compare with EXPECTED;
      if --actual is given, also compare ACTUAL against EXPECTED (the
      production-parity check once #7/#8 outputs exist).

Exit codes: 0 = match, 1 = mismatch, 2 = usage / unreadable input.
This tool makes no claim of production parity until real #7/#8 files
are compared with it.
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from oracle import InvalidInput, UnsupportedCoverage, evaluate  # noqa: E402


def canonical(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False)


def _load(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def _first_diff(a, b, path="$"):
    if type(a) is not type(b) and not (isinstance(a, (int, float))
                                       and isinstance(b, (int, float))):
        return f"{path}: type differs"
    if isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a:
                return f"{path}.{k}: missing in expected"
            if k not in b:
                return f"{path}.{k}: missing in actual"
            d = _first_diff(a[k], b[k], f"{path}.{k}")
            if d:
                return d
        return None
    if isinstance(a, list):
        if len(a) != len(b):
            return f"{path}: length {len(a)} != {len(b)}"
        for i, (x, y) in enumerate(zip(a, b)):
            d = _first_diff(x, y, f"{path}[{i}]")
            if d:
                return d
        return None
    if a != b:
        return f"{path}: {a!r} != {b!r}"
    return None


def compare_docs(expected, actual):
    """Return None on canonical match, else a first-difference string."""
    return _first_diff(expected, actual)


def main(argv):
    # Simple manual parsing: stdlib argparse kept out to stay tiny.
    args = list(argv)
    input_path = expected_path = actual_path = None
    positional = []
    i = 0
    while i < len(args):
        tok = args[i]
        if tok in ("--input", "--expected", "--actual"):
            if i + 1 >= len(args):
                print(f"missing value for {tok}", file=sys.stderr)
                return 2
            if tok == "--input":
                input_path = args[i + 1]
            elif tok == "--expected":
                expected_path = args[i + 1]
            else:
                actual_path = args[i + 1]
            i += 2
        else:
            positional.append(tok)
            i += 1
    try:
        if positional and not (input_path or expected_path or actual_path):
            if len(positional) != 2:
                print("usage: compare.py EXPECTED ACTUAL", file=sys.stderr)
                return 2
            expected, actual = _load(positional[0]), _load(positional[1])
            diff = compare_docs(expected, actual)
            if diff is None:
                print("PASS canonical match")
                return 0
            print(f"FAIL {diff}")
            return 1
        if expected_path is None:
            print("usage: compare.py --input SNAPSHOT --expected DECISION",
                  file=sys.stderr)
            return 2
        expected = _load(expected_path)
        docs = []
        if input_path:
            try:
                docs.append(("oracle", evaluate(_load(input_path))))
            except InvalidInput as exc:
                docs.append(("oracle-invalid", {"errors": [
                    {"path": p, "code": c} for p, c in exc.errors]}))
            except UnsupportedCoverage as exc:
                print(f"FAIL oracle unsupported coverage: {exc}")
                return 1
        if actual_path:
            docs.append(("actual", _load(actual_path)))
        if not docs:
            print("nothing to compare", file=sys.stderr)
            return 2
        status = 0
        for label, doc in docs:
            diff = compare_docs(expected, doc)
            if diff is None:
                print(f"PASS {label} matches expected")
            else:
                print(f"FAIL {label}: {diff}")
                status = 1
        return status
    except (OSError, json.JSONDecodeError, KeyError, TypeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
