#!/bin/sh
# Offline updater verification on Linux: production-key manifest signature,
# tamper rejection, verified package staging, signed-plan helper enforcement,
# success, rollback, downgrade refusal and concurrent-lock refusal.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
KEY=${XTERM_UPDATE_SIGNING_KEY:-/data/Projects/0xTerm-preview/update-signing/update-signing-key.pem}
XTERM=${XTERM_BIN:-$(dirname "$0")/../target/debug/xterm}
HELPER=${HELPER_BIN:-$(dirname "$XTERM")/xterm-update-helper}
PY=${PYTHONPATH:-/data/Projects/.cargo-target/0xTerm/qa-python}
WORK=$(mktemp -d "${TMPDIR:-/tmp}/0xterm-updater-XXXXXX")
trap 'rm -rf "$WORK"' EXIT
if [ ! -f "$KEY" ]; then echo "signing key fixture missing: $KEY" >&2; exit 77; fi
if ! PYTHONPATH="$PY" python3 -c "import cryptography" >/dev/null 2>&1; then
  echo "python cryptography missing; set PYTHONPATH" >&2
  exit 77
fi
printf 'fixture\n' > "$WORK/notes.txt"
mkdir -p "$WORK/install"
printf '#!/bin/sh\necho "0xTerm 1.0.8"\n' > "$WORK/install/xterm"
chmod 755 "$WORK/install/xterm"
printf '#!/bin/sh\necho "old gui"\n' > "$WORK/install/0xTerm.exe"
chmod 755 "$WORK/install/0xTerm.exe"

cat > "$WORK/installer-ok.sh" <<'EOF'
#!/bin/sh
for a in "$@"; do case "$a" in /DIR=*) D="${a#/DIR=}";; esac; done
[ -n "${TEST_INSTALL_DIR:-}" ] && D="$TEST_INSTALL_DIR"
printf '#!/bin/sh\necho "0xTerm 1.0.9"\n' > "$D/xterm"
chmod +x "$D/xterm"
exit 0
EOF
cat > "$WORK/installer-fail.sh" <<'EOF'
#!/bin/sh
for a in "$@"; do case "$a" in /DIR=*) D="${a#/DIR=}";; esac; done
[ -n "${TEST_INSTALL_DIR:-}" ] && D="$TEST_INSTALL_DIR"
printf '#!/bin/sh\necho "0xTerm 9.9.9"\n' > "$D/xterm"
chmod +x "$D/xterm"
exit 7
EOF
chmod 755 "$WORK/installer-ok.sh" "$WORK/installer-fail.sh"

# Build and sign a manifest per installer using the production key.
for name in ok fail; do
  python3 "$ROOT/scripts/make-update-manifest.py" \
    --version 1.0.9 --channel stable --platform linux --arch x86_64 \
    --package-type linux-tar --artifact "$WORK/installer-$name.sh" \
    --release-id 77 --release-url https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.9 \
    --published-at 2026-12-21T00:00:00Z --notes-file "$WORK/notes.txt" --min-version 1.0.0 \
    --out "$WORK/unsigned-$name.json" >/dev/null
  PYTHONPATH="$PY" python3 "$ROOT/scripts/sign-update-manifest.py" \
    --key "$KEY" --in "$WORK/unsigned-$name.json" --out "$WORK/signed-$name.json" >/dev/null
done

# First check the app's CLI verifier accepts the signed manifest and rejects a tampered one.
"$XTERM" --verify-update-manifest "$WORK/signed-ok.json" | grep -q "version=1.0.9"
python3 - "$WORK/signed-ok.json" "$WORK/tampered.json" <<'PY'
import json, pathlib, sys
d = json.loads(pathlib.Path(sys.argv[1]).read_text())
d["notes"] = "tamper"
pathlib.Path(sys.argv[2]).write_text(json.dumps(d))
PY
if "$XTERM" --verify-update-manifest "$WORK/tampered.json" >/dev/null 2>&1; then
  echo "tampered manifest accepted" >&2; exit 1
fi

python3 - "$WORK" <<'PY'
import hashlib, json, pathlib, sys
w = pathlib.Path(sys.argv[1])
install = w / "install"
FIELDS = ["schema","version","channel","platform","arch","package_type","filename",
          "size","sha256","release_id","release_url","published_at","notes","min_version"]
def canonical(d):
    return json.dumps({k: d[k] for k in FIELDS}, separators=(",", ":"), ensure_ascii=False)
def plan(name, version="1.0.9", version_override=None, tamper_hash=False):
    artifact = w / f"installer-{name}.sh"
    data = artifact.read_bytes()
    signed = json.loads((w / f"signed-{name}.json").read_text())
    payload = canonical(signed)
    sig = signed["signature"]
    sha = hashlib.sha256(data).hexdigest()
    if tamper_hash:
        sha = "0" * 64
    p = {
        "schema": 1, "version": version_override or version,
        "installer_path": str(artifact), "installer_sha256": sha,
        "installer_size": len(data), "install_dir": str(install),
        "app_exe": str(install / "0xTerm.exe"), "wait_pid": 0, "restart": False,
        "rollback_dir": str(w / f"rollback-{name}"), "log_path": str(w / f"install-{name}.log"),
        "result_path": str(w / f"result-{name}.json"), "created": 0,
        "manifest_payload": payload, "manifest_signature": sig,
    }
    (w / f"plan-{name}.json").write_text(json.dumps(p))
plan("ok")
plan("fail")
# Tampered plan copy: signed manifest still says hash X but plan/hash changed.
import copy
base = json.loads((w / "plan-ok.json").read_text())
t = copy.deepcopy(base)
t["installer_sha256"] = "1" * 64
t["result_path"] = str(w / "result-tampered.json")
(w / "plan-tampered.json").write_text(json.dumps(t))
# Wrong version in plan vs signed manifest.
v = copy.deepcopy(base)
v["version"] = "2.0.0"
v["result_path"] = str(w / "result-wrongver.json")
(w / "plan-wrongver.json").write_text(json.dumps(v))
# Unsigned plan (no manifest payload) must be rejected.
u = copy.deepcopy(base)
u["manifest_payload"] = ""
u["manifest_signature"] = ""
u["result_path"] = str(w / "result-unsigned.json")
(w / "plan-unsigned.json").write_text(json.dumps(u))
PY

# Unsigned / tampered plans must fail closed and leave the install untouched.
for p in unsigned tampered wrongver; do
  TEST_INSTALL_DIR="$WORK/install" "$HELPER" --plan "$WORK/plan-$p.json" || true
  grep -q '"status": "rolled_back"' "$WORK/result-$p.json"
  "$WORK/install/xterm" --version | grep -q "0xTerm 1.0.8"
done

# Positive: verified signed plan applies.
cp "$HELPER" "$WORK/helper"
TEST_INSTALL_DIR="$WORK/install" "$HELPER" --plan "$WORK/plan-ok.json"
grep -q '"status": "applied"' "$WORK/result-ok.json"
"$WORK/install/xterm" --version | grep -q "0xTerm 1.0.9"

# Downgrade refusal: reset to 1.0.9 and ask for 1.0.9 again.
rm -rf "$WORK/rollback-ok" "$WORK/result-ok.json"
TEST_INSTALL_DIR="$WORK/install" "$HELPER" --plan "$WORK/plan-ok.json" || true
grep -q '"status": "rolled_back"' "$WORK/result-ok.json"
grep -q "not newer" "$WORK/result-ok.json"

# Rollback on installer failure from 1.0.8.
printf '#!/bin/sh\necho "0xTerm 1.0.8"\n' > "$WORK/install/xterm"; chmod +x "$WORK/install/xterm"
TEST_INSTALL_DIR="$WORK/install" "$HELPER" --plan "$WORK/plan-fail.json" || true
grep -q '"status": "rolled_back"' "$WORK/result-fail.json"
"$WORK/install/xterm" --version | grep -q "0xTerm 1.0.8"

# Concurrent installation lock: pre-create a fresh lock file, helper must refuse.
mkdir -p "$WORK/cfg/xterm-rs/updates"
now=$(date +%s)
printf '%s holder\n' "$now" > "$WORK/cfg/xterm-rs/updates/install.lock"
XDG_CONFIG_HOME="$WORK/cfg" HOME="$WORK/cfg" TEST_INSTALL_DIR="$WORK/install" \
  "$HELPER" --plan "$WORK/plan-ok.json" || true
grep -q '"status": "busy"' "$WORK/result-ok.json"
"$WORK/install/xterm" --version | grep -q "0xTerm 1.0.8"
echo "updater-linux-ok"
