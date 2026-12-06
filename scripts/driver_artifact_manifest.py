"""Snapshot the exact top-level set of normal driver downloads."""
import hashlib
import json
from pathlib import Path
import sys


def manifest(root):
    root = Path(root)
    outputs = sorted(root.iterdir())
    jlms = [path for path in outputs if path.suffix.upper() == ".JLM"]
    clients = [path for path in outputs if path.suffix.upper() == ".COM"]
    files = [*jlms, *clients, root / "WIFIGATE.BAT"]
    if not jlms or not clients:
        raise ValueError("required driver or client outputs are missing")
    result = {}
    for path in files:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"non-regular output: {path.name}")
        with path.open("rb") as handle:
            result[path.name] = hashlib.file_digest(handle, "sha256").hexdigest()
    return result


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: driver_artifact_manifest.py OUT_DIR")
    print(json.dumps(manifest(sys.argv[1]), sort_keys=True, indent=2))
