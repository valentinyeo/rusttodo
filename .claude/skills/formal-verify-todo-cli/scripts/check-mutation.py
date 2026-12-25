#!/usr/bin/env python3
import subprocess
import sys


def main() -> int:
    print("1/2 Running formal invariants with intentional break-invariant mutation...")
    broken = subprocess.run(
        ["cargo", "test", "--test", "formal_invariants", "--features", "break-invariant"],
        capture_output=True,
        text=True,
        check=False,
    )
    if broken.returncode == 0:
        print("FAIL: formal verifier did NOT catch break-invariant mutation!", file=sys.stderr)
        return 1
    print("OK: formal verifier caught break-invariant mutation with a failing test.")

    print("2/2 Running formal invariants on real unmutated code...")
    clean = subprocess.run(
        ["cargo", "test", "--test", "formal_invariants"],
        capture_output=True,
        text=True,
        check=False,
    )
    if clean.returncode != 0:
        print(clean.stdout)
        print(clean.stderr, file=sys.stderr)
        print("FAIL: clean formal invariants did not pass!", file=sys.stderr)
        return 1
    print("PASS: formal invariants pass cleanly and fail on broken variant.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
