#!/usr/bin/env python3
"""Fail if anything private is about to be published.

Run before every release: it checks the tracked tree, the whole git history, and - when
given a path - a built exe, for the kind of detail that has slipped out before.

    python3 tools/check_private_info.py                 # tree + history
    python3 tools/check_private_info.py "TF2 Sorter.exe"  # also the binary
"""
import re
import subprocess
import sys

# The Steam account, the Windows account, home paths, and anything that looks like a key.
# fixtures may carry an obviously synthetic id; anything else 17-digit is treated as real
SAFE_STEAM_IDS = {b"76561190000000000"}
# contacts baked into the libraries and cert store we link
SAFE_EMAILS = {b"appro@openssl.org", b"info@e-szigno.hu"}

# built from pieces so this file does not itself contain the strings it looks for (it is
# scanned like everything else, and a detector that matches itself is useless)
_APPDATA = b"App" + b"Data"
_USERS = b"Us" + b"ers"

PATTERNS = [
    (re.compile(rb"7656119\d{10}"), "SteamID"),
    (re.compile(rb"[A-Za-z]:[\/]" + _USERS + rb"[\/]", re.I), "absolute user path"),
    (re.compile(_APPDATA + rb"[\/]", re.I), "app-data path"),
    (re.compile(rb"[\w.+-]+@[\w-]+\.[\w.]{2,}"), "email address"),
    (re.compile(rb"\b[0-9A-F]{32}\b"), "32-hex key"),
]


def scan(name: str, data: bytes, hits: list) -> None:
    for pattern, label in PATTERNS:
        for m in pattern.finditer(data):
            value = m.group(0)
            if label == "SteamID" and value in SAFE_STEAM_IDS:
                continue
            if label == "email address" and value.lower().rstrip(b"0") in SAFE_EMAILS:
                continue
            hits.append((name, label, value[:40].decode("utf-8", "replace")))


def main() -> int:
    hits = []

    # 1. tracked files
    files = subprocess.run(["git", "ls-files"], capture_output=True).stdout.decode().split()
    for path in files:
        with open(path, "rb") as fh:
            scan(path, fh.read(), hits)

    # 2. every commit, every blob (a public repo publishes history too)
    revs = subprocess.run(
        ["git", "log", "--all", "--pretty=%H"], capture_output=True
    ).stdout.decode().split()
    for rev in revs:
        names = subprocess.run(
            ["git", "ls-tree", "-r", "--name-only", rev], capture_output=True
        ).stdout.decode().split()
        for name in names:
            blob = subprocess.run(
                ["git", "show", f"{rev}:{name}"], capture_output=True
            ).stdout
            scan(f"{rev[:8]}:{name}", blob, hits)

    # 3. the binary, if asked
    for extra in sys.argv[1:]:
        with open(extra, "rb") as fh:
            scan(extra, fh.read(), hits)

    if hits:
        print(f"PRIVATE INFO FOUND ({len(hits)}):")
        for name, label, sample in hits[:40]:
            print(f"  {name}: {label}: {sample}")
        return 1
    print("clean: no private info in the tree, the history, or the binaries checked")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
