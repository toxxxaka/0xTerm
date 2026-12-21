#!/usr/bin/env python3
"""Build an unsigned 0xTerm update manifest for one release artifact.
Sign the result with scripts/sign-update-manifest.py using the protected key.
"""
import argparse, hashlib, json, pathlib, sys

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--channel", choices=["stable", "pre"], default="stable")
    ap.add_argument("--platform", required=True)
    ap.add_argument("--arch", required=True)
    ap.add_argument("--package-type", required=True)
    ap.add_argument("--artifact", required=True)
    ap.add_argument("--release-id", required=True, type=int)
    ap.add_argument("--release-url", required=True)
    ap.add_argument("--published-at", default="")
    ap.add_argument("--min-version", default="1.0.0")
    ap.add_argument("--notes-file", default="")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    artifact = pathlib.Path(a.artifact)
    if not artifact.is_file():
        sys.exit(f"artifact not found: {artifact}")
    data = artifact.read_bytes()
    notes = pathlib.Path(a.notes_file).read_text(encoding="utf-8")[:6000] if a.notes_file else ""
    manifest = {
        "schema": 1,
        "version": a.version.lstrip("vV"),
        "channel": a.channel,
        "platform": a.platform,
        "arch": a.arch,
        "package_type": a.package_type,
        "filename": artifact.name,
        "size": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "release_id": a.release_id,
        "release_url": a.release_url,
        "published_at": a.published_at,
        "notes": notes,
        "min_version": a.min_version,
    }
    pathlib.Path(a.out).write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print("wrote", a.out, manifest["sha256"])

if __name__ == "__main__":
    main()
