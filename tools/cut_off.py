#!/usr/bin/env python3
"""Kills `ns2 backup` again and again in the middle, and says whether the helper on the console survives.

    tools/cut_off.py <address> <empty work folder> [rounds]     (keeps what it copied: delete the folder yourself)
"""
import pathlib
import socket
import subprocess
import sys

NS2 = pathlib.Path(__file__).parent.parent / "engine/target/release/ns2"


def main() -> int:
    console, work, rounds = sys.argv[1], pathlib.Path(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 14
    for i in range(rounds):
        cmd = [NS2, "--state", ".local/ns2", console, "backup", work / str(i)]
        try:
            subprocess.run(cmd, timeout=2.5 + i * 0.37 % 4, capture_output=True)
        except subprocess.TimeoutExpired:
            pass
        try:
            socket.create_connection((console, 9140), 3).close()
        except OSError as e:
            print(f"round {i}: the helper is gone: {e}")
            return 1
    print(f"{rounds} rounds, the helper still answers")
    return 0


if __name__ == "__main__":
    sys.exit(main())
