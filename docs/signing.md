# Code signing and trust

## Current status

- **Windows**: binaries and the Inno Setup installer are **not** Authenticode
  signed. Windows SmartScreen may show an "unknown publisher" warning. No
  reputation bypass or false signing metadata is included.
- **macOS**: the app bundle is **ad-hoc signed** (`codesign --sign -`) so the
  bundle has a valid local signature for development smoke tests. It is **not**
  signed with an Apple Developer ID and is **not** notarized. Gatekeeper will
  block it on stock Macs until proper signing/notarization is performed. The
  project does not provide `xattr -d com.apple.quarantine` or equivalent
  Gatekeeper-bypass instructions.
- **Linux**: packages are not GPG signed by a repository key. Integrity is
  provided by release `SHA256SUMS.txt` and GitHub build provenance
  attestations. Distribution repositories (apt/dnf/pacman) may add their own
  signatures when packaging.

## Windows Authenticode requirements

To sign Windows builds, the maintainer needs:

1. A code-signing certificate (OV or EV) or access to a cloud signing service
   (Azure Trusted Signing / HSM-backed certificate).
2. The certificate's private key stored in a hardware token/HSM or CI secret
   service; never commit certificates, passwords or PFX files to the
   repository.
3. `signtool.exe` from the Windows SDK and a timestamp server URL.
4. Signing steps applied in this order: sign `xterm.exe` and `xtermd.exe`,
   then sign the generated installer `0xTerm-v<version>-windows-x86_64-setup.exe`,
   and timestamp every signature.
5. Optionally configure Inno Setup's `SignTool` directive and the
   `SignTool`/`SignedUninstaller` settings only when a certificate is
   available.

CI should make signing conditional on secrets being present so forks and pull
requests still build unsigned artifacts without failing. Verification:
`signtool verify /pa /v <file>` and checking the publisher name in the
installer's VersionInfo.

## macOS Developer ID and notarization requirements

To ship a trusted macOS app, the maintainer needs:

1. An Apple Developer Program membership and a **Developer ID Application**
   certificate with its private key in the login/CI keychain.
2. Hardened Runtime enabled during signing (`--options runtime`) and a
   `codesign` invocation using `--timestamp` and the Developer ID identity.
3. A notarization credential (Apple ID app-specific password, API key, or
   `notarytool` keychain profile). Submit the signed DMG or ZIP with
   `xcrun notarytool submit --wait`, then staple the ticket with
   `xcrun stapler staple <dmg-or-app>`.
4. Gatekeeper assessment: `spctl --assess --type execute --verbose=4 0xTerm.app`.

Ad-hoc signing in `scripts/package-macos.sh` must be replaced or supplemented
by these steps only when credentials are available; it must not be presented
as trusted distribution.

## Linux signing

- Release checksums (`SHA256SUMS.txt`) are generated in CI and can be verified
  with `sha256sum -c`.
- Build provenance attestations are published via GitHub artifact attestations
  and can be checked with `gh attestation verify <artifact> --repo toxxxaka/0xTerm`.
- If packages are uploaded to third-party repositories (apt/dnf/AUR), those
  repositories may require their own package signatures or source-build
  recipes. The project does not claim repository GPG signing unless explicitly
  configured.
