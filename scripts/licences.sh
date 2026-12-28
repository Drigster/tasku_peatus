#!/usr/bin/env bash
# Regenerates src/assets/licences.json, the licences of everything the app ships,
# for its Licences page. Run it before a release, or after changing dependencies.
#
# Needs cargo-about (cargo install --locked --features cli cargo-about) and python3.
# The licences cargo-about accepts are listed in about.toml.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

raw="$(mktemp)"
trap 'rm -f "$raw"' EXIT
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo about generate --format json -o "$raw"

# Keeps only what the page shows: each licence text, its name and the crates
# under it. The app itself has no licence yet, so it isn't listed.
python3 - "$raw" src/assets/licences.json <<'PY'
import json
import sys

raw, out = sys.argv[1:]
about = json.load(open(raw))

licences = []
apache = None
for licence in about["licenses"]:
    crates = sorted(
        {
            f'{used["crate"]["name"]} {used["crate"]["version"]}'
            for used in licence["used_by"]
            if used["crate"]["name"] != "tasku_peatus"
        }
    )
    if not crates:
        continue
    licences.append({"name": licence["name"], "crates": crates, "text": licence["text"]})
    if licence["id"] == "Apache-2.0" and apache is None:
        apache = licence

# The Android app's Java and Kotlin libraries, which cargo doesn't know about.
# All are under the Apache License 2.0.
licences.append(
    {
        "name": apache["name"],
        "crates": [
            "AndroidX AppCompat",
            "AndroidX ConstraintLayout",
            "AndroidX Core",
            "AndroidX Startup",
            "Kotlin standard library",
            "Material Components for Android",
        ],
        "text": apache["text"],
    }
)

licences.sort(key=lambda licence: (licence["name"], licence["crates"][0].lower()))
with open(out, "w") as file:
    json.dump(licences, file, ensure_ascii=False, separators=(",", ":"))
    file.write("\n")
print(f"Wrote {len(licences)} licences to {out}")
PY
