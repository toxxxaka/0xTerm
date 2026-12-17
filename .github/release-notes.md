## 0xTerm @VERSION@

First cross-platform distribution of 0xTerm with native Linux packages, a Windows installer, and a macOS universal app bundle.

### Download

| Platform | Architecture | Package |
| --- | --- | --- |
| Linux | x86_64 / amd64 | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` |
| Linux | ARM64 | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` |
| Windows 10 22H2 / 11 | x86_64 | Inno Setup installer (per-user, no admin), portable `.zip` |
| macOS 11+ | universal (arm64 + x86_64) | `.dmg` app bundle |

### Integrity and verification

- Verify downloads with `SHA256SUMS.txt` (`sha256sum -c SHA256SUMS.txt`).
- The CycloneDX SBOM is attached as `0xTerm-v@VERSION@-sbom.cdx.json`.
- Build provenance attestations are published for release artifacts (`gh attestation verify <file> --repo toxxxaka/0xTerm`).
- This draft release is prepared automatically and must be reviewed before publishing.

### Signing status

Windows artifacts are **unsigned**; Windows SmartScreen may warn about an unknown publisher. The macOS app is **ad-hoc signed only** and is not Developer ID signed or notarized; Gatekeeper requires a Developer ID signature and notarization for normal distribution. No Gatekeeper bypass is included. See `docs/signing.md`.

### Compatibility and limitations

See `docs/compatibility.md` and `docs/verification.md` in the repository. Linux x86_64 and ARM64 packages are built in Debian 11 containers (glibc 2.31 baseline). Linux packages install `/usr/bin/xterm` and conflict with the classic X11 `xterm` package.
