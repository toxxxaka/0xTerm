#!/usr/bin/env python3
"""Generate a CycloneDX 1.5 SBOM from Cargo.lock metadata (no third-party modules)."""
from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import subprocess
import uuid
from pathlib import Path

WORKSPACE_NAMES = {"xterm", "xterm-core", "xterm-daemon"}
CUSTOM_LICENSE = {"license": {"name": "xTerm Non-Commercial License 1.0"}}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    root = args.root.resolve()

    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked"],
            cwd=root,
        )
    )

    key_by_id = {}
    components = {}
    version = "0.0.0"
    for pkg in meta["packages"]:
        key = f"{pkg['name']}@{pkg['version']}"
        key_by_id[pkg["id"]] = key
        if pkg["name"] == "xterm":
            version = pkg["version"]
        pkg_type = "application" if pkg["name"] == "xterm" else "library"
        component = {
            "type": pkg_type,
            "bom-ref": key,
            "name": pkg["name"],
            "version": pkg["version"],
            "purl": f"pkg:cargo/{pkg['name']}@{pkg['version']}",
        }
        if pkg["name"] in WORKSPACE_NAMES:
            component["licenses"] = [CUSTOM_LICENSE]
        elif pkg.get("license"):
            component["licenses"] = [{"expression": pkg["license"]}]
        components[key] = component

    dependencies = []
    for node in meta.get("resolve", {}).get("nodes", []):
        ref = key_by_id.get(node["id"])
        if not ref:
            continue
        depends_on = sorted(
            {
                key_by_id[dep["pkg"]]
                for dep in node.get("deps", [])
                if dep["pkg"] in key_by_id
            }
        )
        dependencies.append({"ref": ref, "dependsOn": depends_on})
    dependencies.sort(key=lambda item: item["ref"])

    epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if epoch:
        timestamp = dt.datetime.fromtimestamp(int(epoch), dt.timezone.utc)
    else:
        timestamp = dt.datetime.now(dt.timezone.utc)
    app_ref = f"xterm@{version}"

    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": "urn:uuid:"
        + str(
            uuid.uuid5(
                uuid.NAMESPACE_URL,
                f"https://github.com/toxxxaka/0xTerm/sbom/{version}",
            )
        ),
        "version": 1,
        "metadata": {
            "timestamp": timestamp.strftime("%Y-%m-%dT%H:%M:%SZ"),
            "tools": {
                "components": [
                    {
                        "type": "application",
                        "name": "0xTerm SBOM generator",
                        "version": "1",
                    }
                ]
            },
            "component": {
                "type": "application",
                "bom-ref": app_ref,
                "name": "0xTerm",
                "version": version,
                "licenses": [CUSTOM_LICENSE],
            },
        },
        "components": [
            components[key] for key in sorted(components) if key != app_ref
        ],
        "dependencies": dependencies,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(bom, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {args.output} ({len(bom['components'])} components)")


if __name__ == "__main__":
    main()
