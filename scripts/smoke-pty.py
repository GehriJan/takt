#!/usr/bin/env python3
"""End-to-end PTY smoke harness for takt.

Verifies real terminal rendering, alternate-screen cleanup, 40x12 layout
degradation, Live View + Bar-quantized Preset stepping, and zero auto-writes to
user config or external YAML Setlist files. Requires no audio hardware.
"""

from __future__ import annotations

import fcntl
import os
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

ANSI_RE = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
LEAVE_ALT_SCREEN = b"\x1b[?1049l"

SAMPLE_SETLIST = """\
name: Smoke Gig
presets:
  - name: Opener
    tempo: 124
    meter: 4/4
    kit: woodblock
  - name: Balkan 7/8
    tempo: 144
    meter: 7/8
    grouping: 2+2+3
    kit: percussion
"""


def strip_ansi(raw: bytes) -> str:
    return ANSI_RE.sub("", raw.decode("utf-8", errors="replace"))


def set_pty_size(fd: int, cols: int, rows: int) -> None:
    winsize = struct.pack("HHHH", rows, cols, 0, 0)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, winsize)


def read_until(
    fd: int,
    proc: subprocess.Popen[bytes],
    needles: list[str],
    timeout: float = 4.0,
) -> bytes:
    """Drain PTY output until all needles appear in stripped text or timeout."""
    buf = bytearray()
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        remaining = max(0.02, min(0.1, deadline - time.monotonic()))
        rlist, _, _ = select.select([fd], [], [], remaining)
        if rlist:
            try:
                chunk = os.read(fd, 8192)
                if not chunk:
                    break
                buf.extend(chunk)
            except OSError:
                break
            text = strip_ansi(bytes(buf))
            if needles and all(n in text for n in needles):
                return bytes(buf)
        elif proc.poll() is not None:
            break
    return bytes(buf)


def drain_until_exit(fd: int, proc: subprocess.Popen[bytes], timeout: float = 4.0) -> tuple[int, bytes]:
    buf = bytearray()
    deadline = time.monotonic() + timeout
    eof = False
    while time.monotonic() < deadline:
        if not eof:
            rlist, _, _ = select.select([fd], [], [], 0.05)
            if rlist:
                try:
                    chunk = os.read(fd, 8192)
                    if chunk:
                        buf.extend(chunk)
                    else:
                        eof = True
                except OSError:
                    eof = True
        if proc.poll() is not None:
            # Drain any remaining buffered bytes (e.g. leave-alternate-screen sequence).
            while not eof and select.select([fd], [], [], 0.05)[0]:
                try:
                    chunk = os.read(fd, 8192)
                    if chunk:
                        buf.extend(chunk)
                    else:
                        eof = True
                except OSError:
                    eof = True
            return proc.returncode, bytes(buf)
        if eof:
            time.sleep(0.02)
    proc.kill()
    proc.wait()
    raise AssertionError(f"takt did not exit within {timeout}s")


def run_pty_session(
    binary: Path,
    args: list[str],
    cols: int,
    rows: int,
    env: dict[str, str],
    steps: list[tuple[bytes | None, list[str]]],
) -> tuple[int, bytes]:
    """Run takt in a real PTY through (keys_to_send, expected_substrings) steps."""
    master, slave = pty.openpty()
    set_pty_size(slave, cols, rows)

    def make_controlling_tty() -> None:
        os.setsid()
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)

    proc = subprocess.Popen(
        [str(binary), *args],
        stdin=slave,
        stdout=slave,
        stderr=slave,
        env=env,
        close_fds=True,
        preexec_fn=make_controlling_tty,
    )
    os.close(slave)

    all_raw = bytearray()
    try:
        for send_bytes, expect in steps:
            if send_bytes is not None:
                os.write(master, send_bytes)
            chunk = read_until(master, proc, expect)
            all_raw.extend(chunk)
            full_text = strip_ansi(bytes(all_raw))
            for needle in expect:
                if needle not in full_text:
                    raise AssertionError(
                        f"Expected {needle!r} in PTY output ({cols}x{rows}, args={args}).\n"
                        f"Captured text tail:\n{full_text[-800:]}"
                    )

        os.write(master, b"q")
        code, tail = drain_until_exit(master, proc)
        all_raw.extend(tail)
        return code, bytes(all_raw)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        try:
            os.close(master)
        except OSError:
            pass


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    cargo_args = ["cargo", "build", "--bin", "takt"]
    if "--offline" in sys.argv[1:]:
        cargo_args.append("--offline")

    subprocess.run(cargo_args, cwd=root, check=True)
    binary = root / "target" / "debug" / "takt"
    if not binary.exists():
        raise AssertionError(f"Expected built binary at {binary}")

    with tempfile.TemporaryDirectory(prefix="takt-smoke-") as tmp:
        tmp_path = Path(tmp)
        config_dir = tmp_path / "config"
        config_dir.mkdir()
        setlist_path = tmp_path / "gig.yaml"
        setlist_path.write_text(SAMPLE_SETLIST, encoding="utf-8")

        env = os.environ.copy()
        env["TERM"] = "xterm-256color"
        env["TAKT_CONFIG_DIR"] = str(config_dir)

        # 1. Rehearsal View at 90x28 + clean alternate-screen restore.
        code, raw = run_pty_session(
            binary,
            ["--visual-only"],
            90,
            28,
            env,
            [
                (
                    None,
                    [
                        "[1] Metronome",
                        "[2] Rhythm & Accents",
                        "[3] Setlist & Presets",
                        "[4] Sound Kit & Mix",
                        "Visual only",
                    ],
                )
            ],
        )
        assert code == 0, f"Rehearsal View exited with {code}"
        assert LEAVE_ALT_SCREEN in raw, "Terminal did not leave alternate screen on exit"

        # 2. Minimum 40x12 compact layout renders cleanly without "Terminal too small".
        code, raw = run_pty_session(
            binary,
            ["--visual-only"],
            40,
            12,
            env,
            [(None, ["120.0 BPM"])],
        )
        assert code == 0, f"40x12 exited with {code}"
        assert "Terminal too small" not in strip_ansi(raw), "40x12 wrongly showed Terminal too small"
        assert LEAVE_ALT_SCREEN in raw, "40x12 did not leave alternate screen on exit"

        # 3. Below minimum (39x12) shows clear resize notice.
        code, raw = run_pty_session(
            binary,
            ["--visual-only"],
            39,
            12,
            env,
            [(None, ["Terminal too small"])],
        )
        assert code == 0, f"39x12 exited with {code}"
        assert LEAVE_ALT_SCREEN in raw, "39x12 did not leave alternate screen on exit"

        # 4. Live View launch, Bar-quantized Preset stepping, view toggle, zero auto-writes.
        code, raw = run_pty_session(
            binary,
            ["--setlist", str(setlist_path), "--live", "--visual-only"],
            100,
            28,
            env,
            [
                (None, ["LIVE VIEW", "Opener"]),
                (b" ", ["PLAYING"]),
                (b"n", ["NEXT BAR: Balkan 7/8"]),
                (b"v", ["[2] Rhythm & Accents"]),
            ],
        )
        assert code == 0, f"Live View exited with {code}"
        assert LEAVE_ALT_SCREEN in raw, "Live View did not leave alternate screen on exit"
        assert (
            setlist_path.read_text(encoding="utf-8") == SAMPLE_SETLIST
        ), "External YAML Setlist was modified without explicit user Save!"
        assert list(config_dir.iterdir()) == [], (
            f"Unexpected files created in TAKT_CONFIG_DIR: {list(config_dir.iterdir())}"
        )

        # 5. CLI --list-kits works without audio hardware.
        kits = subprocess.run(
            [str(binary), "--list-kits"],
            env=env,
            capture_output=True,
            text=True,
            check=True,
        )
        for builtin in ("woodblock", "mechanical", "digital", "percussion"):
            assert builtin in kits.stdout.lower(), (
                f"Missing built-in Sound Kit {builtin} in --list-kits"
            )

    print("PTY smoke checks passed (5/5 scenarios).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
