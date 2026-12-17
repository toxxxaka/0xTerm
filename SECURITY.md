# Security policy

## Supported versions

Security fixes are provided for the latest released version on supported
platforms listed in `docs/compatibility.md`.

## Reporting a vulnerability

Please report suspected vulnerabilities privately through the contact options
at <https://0x870x4k3r.tech/> or a private GitHub security advisory if
available. Do not publish exploit details before a fix or mitigation is
available. Include the affected version, platform, reproduction steps and
impact.

## Security model and expectations

- 0xTerm runs shells, tasks, SSH and container commands with the current
  user's privileges. Container profiles are the only isolation boundary.
- Local IPC is private to the current user:
  - Linux/macOS: Unix socket in a `0700` runtime directory; Linux validates
    peer credentials.
  - Windows: loopback TCP with a random 256-bit token stored in the per-user
    runtime directory under `%LOCALAPPDATA%`.
- Configuration files (`session.json`, `preferences.json`, `projects.json`,
  `ssh.json`, prompt settings and audit logs) are stored as plain text in the
  user configuration directory. They can contain hostnames, paths, commands
  and environment metadata; protect the account and backup accordingly.
- OSC 52 clipboard reads/writes are ignored. Paste sanitization strips unsafe
  control characters and may ask for confirmation.
- Release artifacts are unsigned unless explicitly documented otherwise. See
  `docs/signing.md`.
- There is no automatic updater. Review release notes, checksums and
  provenance before installing an update.
