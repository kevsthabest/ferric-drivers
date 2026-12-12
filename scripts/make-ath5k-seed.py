#!/usr/bin/env python3
"""Create a private per-load seed for an approved standalone ATH5K test."""
import argparse
import os
from pathlib import Path
import secrets


def create_seed(directory: Path) -> None:
    target = directory / "NONCE.BIN"
    # Refuse accidental overwrite and never print the seed.
    fd = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o600)
    with os.fdopen(fd, "wb") as file:
        file.write(secrets.token_bytes(32))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("private_directory", type=Path)
    args = parser.parse_args()
    try:
        create_seed(args.private_directory)
    except OSError as exc:
        parser.exit(2, f"seed not created: {exc}\n")
