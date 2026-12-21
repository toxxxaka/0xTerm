#!/usr/bin/env python3
"""Sign an 0xTerm update manifest with an Ed25519 private key (PKCS#8 PEM/DER).

The private key must live outside the repository (protected CI secret or
offline signing host). The signature covers the canonical compact JSON of the
manifest fields in the fixed order below, matching Rust serde_json field order.
Requires `cryptography` (apt: python3-cryptography, pip: cryptography).
"""
import argparse, json, pathlib, sys

FIELDS = [
    "schema", "version", "channel", "platform", "arch", "package_type",
    "filename", "size", "sha256", "release_id", "release_url",
    "published_at", "notes", "min_version",
]

def canonical(payload: dict) -> bytes:
    ordered = {k: payload[k] for k in FIELDS}
    return json.dumps(ordered, separators=(",", ":"), ensure_ascii=False).encode("utf-8")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--key", required=True, help="Ed25519 private key PEM/DER")
    ap.add_argument("--in", dest="src", required=True, help="unsigned manifest JSON")
    ap.add_argument("--out", dest="dst", required=True, help="signed manifest output JSON")
    ap.add_argument("--check", action="store_true", help="verify an existing signature instead")
    args = ap.parse_args()
    data = json.loads(pathlib.Path(args.src).read_text(encoding="utf-8"))
    missing = [k for k in FIELDS if k not in data]
    if missing:
        sys.exit(f"missing manifest fields: {missing}")
    payload = canonical(data)
    try:
        from cryptography.hazmat.primitives import serialization
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
    except ImportError:
        sys.exit("python3-cryptography is required to sign update manifests")
    key_bytes = pathlib.Path(args.key).read_bytes()
    if args.check:
        pub = serialization.load_pem_public_key(key_bytes) if b"PUBLIC" in key_bytes else None
        if pub is None:
            sys.exit("--check expects a public key PEM")
        sig = bytes.fromhex(data["signature"])
        pub.verify(sig, payload)
        print("signature ok")
        return
    key = serialization.load_pem_private_key(key_bytes, password=None)
    if not isinstance(key, Ed25519PrivateKey):
        sys.exit("signing key must be Ed25519")
    sig = key.sign(payload)
    data["signature"] = sig.hex()
    out = {k: data[k] for k in FIELDS + ["signature"]}
    pathlib.Path(args.dst).write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print("signed", args.dst, "signature", sig.hex()[:16] + "…")

if __name__ == "__main__":
    main()
