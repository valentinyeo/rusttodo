#!/usr/bin/env python3
import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path


def exe_name(base: str) -> str:
    return f"{base}.exe" if platform.system() == "Windows" else base


def run_cmd(cmd, env):
    proc = subprocess.run(cmd, env=env, capture_output=True, text=True, check=False)
    return {
        "cmd": cmd,
        "returncode": proc.returncode,
        "stdout": proc.stdout,
        "stderr": proc.stderr,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="End-to-end verification for todo-cli-rs")
    parser.add_argument("--bin-dir", required=True, help="Directory containing compiled binaries")
    args = parser.parse_args()

    bin_dir = Path(args.bin_dir).resolve()
    cli_bin = bin_dir / exe_name("rusttodo")
    panel_bin = bin_dir / exe_name("rusttodopanel")
    if not cli_bin.exists():
        print(f"Missing CLI binary: {cli_bin}", file=sys.stderr)
        return 1

    evidence_dir = Path("artifacts/verify-evidence")
    evidence_dir.mkdir(parents=True, exist_ok=True)
    report_path = evidence_dir / "verify-report.json"

    scratch = Path(tempfile.mkdtemp(prefix="verify-todo-cli-"))
    steps = []
    try:
        store_path = scratch / "nested" / "todo.txt"
        env = os.environ.copy()
        env["TODO_CLI_FILE"] = str(store_path)

        def check(argv, expect_rc=0, expect_stdout_sub=None):
            res = run_cmd(argv, env)
            steps.append(res)
            if res["returncode"] != expect_rc:
                raise AssertionError(f"Expected rc={expect_rc}, got {res}")
            if expect_stdout_sub is not None and expect_stdout_sub not in res["stdout"]:
                raise AssertionError(f"Expected {expect_stdout_sub!r} in stdout: {res}")
            return res

        check([str(cli_bin), "--version"], 0, "rusttodo ")
        check([str(cli_bin), "--doctor"], 0, "ok version=")
        check([str(cli_bin), "path"], 0, str(store_path))
        check([str(cli_bin), "list"], 0, "(no tasks)")
        check([str(cli_bin), "add", "buy", "oat", "milk"], 0, "added #1")
        check([str(cli_bin), "add", "ship", "rust", "rewrite"], 0, "added #2")
        check([str(cli_bin), "done", "1"], 0)

        active_json = check([str(cli_bin), "list", "--json"], 0)
        parsed = json.loads(active_json["stdout"])
        assert len(parsed) == 1 and parsed[0]["i"] == 2 and parsed[0]["text"] == "ship rust rewrite"

        all_json = check([str(cli_bin), "list", "--all", "--json"], 0)
        parsed_all = json.loads(all_json["stdout"])
        assert len(parsed_all) == 2 and parsed_all[0]["done"] is True

        check([str(cli_bin), "edit", "2", "ship", "verified", "rust"], 0)
        check([str(cli_bin), "clear"], 1)
        check([str(cli_bin), "clear", "--done", "--yes"], 0)

        disk_after_clear_done = store_path.read_text(encoding="utf-8")
        assert disk_after_clear_done == "[ ] ship verified rust\n", repr(disk_after_clear_done)
        leftover_tmps = [p.name for p in store_path.parent.iterdir() if ".tmp." in p.name]
        assert not leftover_tmps, f"Leftover temp files: {leftover_tmps}"

        check([str(cli_bin), "rm", "1"], 0)
        check([str(cli_bin), "list"], 0, "(no tasks)")

        panel_info = None
        if panel_bin.exists():
            check([str(panel_bin), "--version"], 0, "rusttodopanel ")
            check([str(panel_bin), "--doctor"], 0, "ok version=")
            check([str(panel_bin), "--self-test"], 0, "self-test ok")
            panel_info = {"path": str(panel_bin), "size_bytes": panel_bin.stat().st_size}

        report = {
            "status": "PASS",
            "timestamp_utc": datetime.now(timezone.utc).isoformat(),
            "platform": platform.platform(),
            "cli_binary": {"path": str(cli_bin), "size_bytes": cli_bin.stat().st_size},
            "panel_binary": panel_info,
            "disk_snapshot_after_clear_done": disk_after_clear_done,
            "steps_executed": len(steps),
            "steps": steps,
        }
        report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(f"PASS: verified {len(steps)} steps, proof saved to {report_path}")
        return 0
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
        if not report_path.exists():
            print("ERROR: proof artifact missing after cleanup", file=sys.stderr)
            return 1


if __name__ == "__main__":
    sys.exit(main())
