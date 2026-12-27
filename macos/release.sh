#!/bin/sh
# Builds, notarizes and publishes a release of the Mac app.
#
#   sh macos/release.sh
#
# Needs Xcode, signed in to the Apple developer account that owns the app
# (Xcode > Settings > Accounts), and a clean, committed working copy.
# Publishes to GitHub, where installed copies look for updates, and to the Gitea
# server that the "origin" remote points to. GitHub needs the gh program, signed in
# with "gh auth login". Updates need the key that macos/setup-updates.sh makes.
set -eu
cd "$(dirname "$0")/.."

say() { printf '\n== %s\n' "$1"; }
fail() { printf '\nerror: %s\n' "$1" >&2; exit 1; }

version=$(sed -n 's/^MARKETING_VERSION = *//p' macos/Config.xcconfig)
tag="v$version"
[ "$version" = "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" ] || fail "Cargo.toml and macos/Config.xcconfig have different versions."
[ -z "$(git status --porcelain)" ] || fail "Commit your changes first, so the release matches the source."
notes=$(awk -v v="## [$version]" 'index($0, v) == 1 { on = 1; next } /^## \[/ { on = 0 } on' CHANGELOG.md)
[ -n "$notes" ] || fail "CHANGELOG.md has no section for $version."
case "$notes" in *TODO:*) fail "Finish the CHANGELOG.md section for $version first." ;; esac

say "Checking GitHub and the update key"
. macos/sparkle-tools.sh
plist() { python3 -c 'import plistlib,sys; print(plistlib.load(open("macos/Info.plist","rb"))[sys.argv[1]])' "$1"; }
build=$(sed -n 's/^CURRENT_PROJECT_VERSION = *//p' macos/Config.xcconfig)
feed=$(plist SUFeedURL)
gh_repo=$(printf '%s' "$feed" | sed -n 's#^https://github.com/\([^/]*/[^/]*\)/releases/latest/download/appcast.xml$#\1#p')
[ -n "$gh_repo" ] || fail "SUFeedURL in macos/Info.plist is not a GitHub release address."
git remote get-url github >/dev/null 2>&1 || fail "There is no remote named github."
command -v gh >/dev/null 2>&1 || fail "Install the gh program, then run: gh auth login"
[ "$(gh repo view "$gh_repo" --json viewerPermission --jq .viewerPermission 2>/dev/null | grep -cE 'ADMIN|MAINTAIN|WRITE')" = 1 ] || fail "gh isn't signed in, or can't write to $gh_repo. Run: gh auth login"
! gh release view "$tag" --repo "$gh_repo" >/dev/null 2>&1 || fail "$tag is already on GitHub. Raise the version with macos/version.sh."
[ -n "$(plist SUPublicEDKey)" ] || fail "Set up updates first: sh macos/setup-updates.sh"
# Installed copies reject anything signed with another key.
[ "$("$keys" --account "$account" -p)" = "$(plist SUPublicEDKey)" ] || fail "The update key in this Mac's keychain is not the one in macos/Info.plist."
# They also ignore a build number that isn't higher than their own.
code=$(curl -sSL -o target/current.xml -w '%{http_code}' "$feed")
case "$code" in
    200)
        current=$(sed -n 's/.*<sparkle:version>\([0-9]*\)<.*/\1/p' target/current.xml | head -1)
        [ -n "$current" ] || fail "The current update feed has no build number."
        [ "$build" -gt "$current" ] || fail "Build $build is not higher than build $current, which is already out. Use macos/version.sh." ;;
    404) ;; # no update has been offered yet
    *) fail "Could not read the current update feed (HTTP $code)." ;;
esac

say "Building GUIWeazle $version"
rm -rf dist
mkdir -p dist
archive=dist/GUIWeazle.xcarchive
xcodebuild -quiet -project GUIWeazle.xcodeproj -scheme GUIWeazle -configuration Release \
    -clonedSourcePackagesDirPath "$packages" -onlyUsePackageVersionsFromResolvedFile \
    -archivePath "$archive" -allowProvisioningUpdates archive

say "Signing with your Developer ID and sending the app to Apple for notarization"
cat > dist/export.plist <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key>
	<string>developer-id</string>
	<key>destination</key>
	<string>upload</string>
	<key>signingStyle</key>
	<string>automatic</string>
</dict>
</plist>
P
xcodebuild -exportArchive -archivePath "$archive" -exportOptionsPlist dist/export.plist \
    -exportPath dist/upload -allowProvisioningUpdates

say "Waiting for Apple. This usually takes a few minutes"
tries=0
until xcodebuild -exportNotarizedApp -archivePath "$archive" -exportPath dist >dist/notarize.log 2>&1; do
    tries=$((tries + 1))
    if [ "$tries" -ge 60 ]; then
        cat dist/notarize.log
        fail "Apple hasn't approved the app after 30 minutes. See Xcode > Window > Organizer for its status."
    fi
    printf '.'
    sleep 30
done

say "Making the installer"
SRCROOT=$PWD BUILT_PRODUCTS_DIR=$PWD/dist sh macos/make-installer.sh
xcrun stapler validate dist/GUIWeazle.app || fail "The app is not notarized, so it was not published."
if LC_ALL=C grep -qF "$HOME" dist/GUIWeazle.app/Contents/MacOS/GUIWeazle; then
    fail "The app contains the path of your home folder, so it was not published."
fi
[ -d dist/GUIWeazle.app/Contents/Frameworks/Sparkle.framework ] || fail "Sparkle is missing from the app, so it could not update itself."
spctl --assess --type execute dist/GUIWeazle.app || fail "Gatekeeper would block the app."
dmg=$(ls dist/GUIWeazle-"$version"-*.dmg)

say "Pushing the source and the $tag tag"
git rev-parse -q --verify "refs/tags/$tag" >/dev/null || git tag -a "$tag" -m "GUIWeazle $version"
[ "$(git rev-parse "$tag^{commit}")" = "$(git rev-parse HEAD)" ] || fail "The tag $tag points to a different commit."
git push origin HEAD "refs/tags/$tag"

case "$dmg" in
    *universal*) chips="Apple or Intel chips" ;;
    *apple-silicon*) chips="Apple chips" ;;
    *) chips="Intel chips" ;;
esac
cat > dist/release-notes.md <<N
GUIWeazle backs up and writes floppy disks with a [Greaseweazle](https://github.com/keirf/greaseweazle), without the command line.

**To install:** download \`GUIWeazle.dmg\`, open it, and drag GUIWeazle to Applications. It needs macOS $(sed -n 's/^MACOSX_DEPLOYMENT_TARGET = \([0-9]*\).*/\1/p' macos/Config.xcconfig) or newer. It is for Macs with $chips.
$notes
N

say "Signing the update"
# The same names every time, so a website can link to the latest version.
mkdir -p dist/github
cp "$dmg" dist/github/GUIWeazle.dmg
(cd dist/github && shasum -a 256 GUIWeazle.dmg > GUIWeazle.dmg.sha256)
signed=$("$sign" --account "$account" dist/github/GUIWeazle.dmg)
SIGNED=$signed VERSION=$version BUILD=$build WEB="https://github.com/$gh_repo" NOTES=$notes python3 macos/appcast.py dist/github/GUIWeazle.dmg > dist/github/appcast.xml

say "Publishing to GitHub"
git push github HEAD:main "refs/tags/$tag"
# gh keeps the release hidden until every file is attached.
gh release create "$tag" dist/github/GUIWeazle.dmg dist/github/GUIWeazle.dmg.sha256 dist/github/appcast.xml \
    --repo "$gh_repo" --verify-tag --latest --title "GUIWeazle $version" --notes-file dist/release-notes.md
tries=0
until curl -fsSL "$feed" 2>/dev/null | cmp -s - dist/github/appcast.xml; do
    tries=$((tries + 1))
    [ "$tries" -lt 12 ] || fail "The release is out, but its update feed isn't available yet. Check $feed in a few minutes."
    sleep 10
done
echo "Installed copies will now find version $version."

# https://host/owner/name.git -> https://host and owner/name
remote=$(git remote get-url origin | sed -E 's#^(https?://)[^/@]*@#\1#; s#\.git$##; s#/$##')
repo=$(printf '%s' "$remote" | sed -E 's#^https?://[^/]+/##')
host=$(printf '%s' "$remote" | sed -E 's#^(https?://[^/]+)/.*#\1#')

say "Publishing to Gitea"
echo "Paste a Gitea access token with permission to write to repositories. It isn't shown or saved."
echo "Make one at $host/user/settings/applications, or press Return to publish by hand."
printf 'Token: '
trap 'stty echo 2>/dev/null || true' EXIT INT TERM
stty -echo 2>/dev/null || true
read -r token || token=
stty echo 2>/dev/null || true
echo

if [ -z "$token" ]; then
    echo "Create the release at $remote/releases/new?tag=$tag"
    echo "Add these files to it: $dmg and $dmg.sha256"
    echo "The text for it is in dist/release-notes.md"
    exit 0
fi

# The token goes to curl on standard input, so it never appears in the process list.
api() { printf 'header = "Authorization: token %s"\n' "$token" | curl -sS --fail-with-body -K - "$@"; }
id_of() { python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])'; }

body=$(TAG=$tag VERSION=$version NOTES=$(cat dist/release-notes.md) python3 -c 'import json,os; e=os.environ; print(json.dumps({"tag_name": e["TAG"], "name": "GUIWeazle " + e["VERSION"], "body": e["NOTES"].strip(), "draft": True}))')
made=$(api -X POST -H "Content-Type: application/json" -d "$body" "$host/api/v1/repos/$repo/releases") || fail "The server refused: $made"
id=$(printf '%s' "$made" | id_of)
for f in "$dmg" "$dmg.sha256"; do
    api -X POST -F "attachment=@$f" "$host/api/v1/repos/$repo/releases/$id/assets?name=$(basename "$f")" >/dev/null || fail "Could not upload $f. The release is saved as a draft."
done
# Only visible once every file is in place.
api -X PATCH -H "Content-Type: application/json" -d '{"draft": false}' "$host/api/v1/repos/$repo/releases/$id" >/dev/null || fail "The files are uploaded, but the release is still a draft."
echo "Done: $remote/releases/tag/$tag"
