#!/usr/bin/env python3
"""Verify a signed 0xTerm update manifest against the embedded public key."""
import json, pathlib, sys
FIELDS = ["schema","version","channel","platform","arch","package_type","filename",
          "size","sha256","release_id","release_url","published_at","notes","min_version"]
KEY_HEX = "08a91b00c4ab19b06260121cda1cac67949e08cdcacaccad61ef918b33f0ec73"
def main():
    if len(sys.argv) != 2:
        sys.exit("usage: verify-update-manifest.py <manifest.json>")
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
    data = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
    missing = [k for k in FIELDS + ["signature"] if k not in data]
    if missing:
        sys.exit(f"manifest missing fields: {missing}")
    if data["schema"] != 1:
        sys.exit("unsupported manifest schema")
    if data["platform"] != "windows" or data["package_type"] != "windows-inno-installer":
        sys.exit("manifest is not a Windows installer manifest")
    if data["arch"] not in ("x86_64", "x64"):
        sys.exit("unexpected manifest architecture")
    if data["channel"] not in ("stable", "pre"):
        sys.exit("invalid channel")
    if len(data["sha256"]) != 64 or any(c not in "0123456789abcdef" for c in data["sha256"].lower()):
        sys.exit("invalid sha256")
    if not isinstance(data["size"], int) or data["size"] <= 0:
        sys.exit("invalid size")
    if len(data["signature"]) != 128:
        sys.exit("invalid signature length")
    payload = json.dumps({k: data[k] for k in FIELDS}, separators=(",", ":"), ensure_ascii=False).encode()
    try:
        Ed25519PublicKey.from_public_bytes(bytes.fromhex(KEY_HEX)).verify(
            bytes.fromhex(data["signature"]), payload)
    except Exception as e:
        sys.exit(f"signature verification failed: {e}")
    expected = f"0xTerm-v{data['version']}-windows-x64-update.json"
    if pathlib.Path(sys.argv[1]).name != expected:
        sys.exit(f"manifest file name must be {expected}")
    print(f"verified manifest for {data['version']} ({data['channel']}) sha256={data['sha256']} size={data['size']}")
if __name__ == "__main__":
    main()
