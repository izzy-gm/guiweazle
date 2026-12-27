#!/bin/sh
# Shows or changes the app's version.
#
#   sh macos/version.sh          print the current version
#   sh macos/version.sh 1.2.3    set a version, raise the build number, start a changelog entry
set -eu
cd "$(dirname "$0")/.."
python3 - "$@" <<'P'
import datetime, re, sys
read = lambda p: open(p, encoding="utf-8").read()
cfg = read("macos/Config.xcconfig")
old = re.search(r"MARKETING_VERSION = (\S+)", cfg)[1]
build = int(re.search(r"CURRENT_PROJECT_VERSION = (\d+)", cfg)[1])
if len(sys.argv) == 1:
    sys.exit(print(f"{old} (build {build})"))
new = sys.argv[1]
if not re.fullmatch(r"\d+\.\d+\.\d+", new):
    sys.exit("Use a version like 1.2.3")
log, toml, lock = read("CHANGELOG.md"), read("Cargo.toml"), read("Cargo.lock")
if f"## [{new}]" in log:
    sys.exit(f"{new} is already in CHANGELOG.md.")
out = {
    # Updates compare the build number, so it goes up every time.
    "macos/Config.xcconfig": cfg.replace(f"MARKETING_VERSION = {old}", f"MARKETING_VERSION = {new}").replace(f"CURRENT_PROJECT_VERSION = {build}", f"CURRENT_PROJECT_VERSION = {build + 1}"),
    "Cargo.toml": toml.replace(f'version = "{old}"', f'version = "{new}"', 1),
    "Cargo.lock": lock.replace(f'name = "guiweazle"\nversion = "{old}"', f'name = "guiweazle"\nversion = "{new}"'),
    "CHANGELOG.md": log.replace("## [", f"## [{new}] - {datetime.date.today()}\n\n- TODO: describe the changes\n\n## [", 1),
}
for p, s in out.items():
    open(p, "w", encoding="utf-8").write(s)
print(f"{old} (build {build}) -> {new} (build {build + 1})")
print("Next: describe the changes in CHANGELOG.md, commit, then run: sh macos/release.sh")
P
