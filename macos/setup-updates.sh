#!/bin/sh
# Run once, on the Mac that makes releases: creates the key that signs updates
# and puts its public half in Info.plist.
#
#   sh macos/setup-updates.sh
#
# The private half stays in the login keychain, under the account "guiweazle".
# Running this again is safe: an existing key is kept.
set -eu
cd "$(dirname "$0")/.."
. macos/sparkle-tools.sh

plist=macos/Info.plist
old=$(python3 -c 'import plistlib; print(plistlib.load(open("macos/Info.plist","rb"))["SUPublicEDKey"])')

if ! key=$("$keys" --account "$account" -p 2>/dev/null); then
    [ -z "$old" ] || fail "Info.plist already has a public key, but its private half isn't in this Mac's keychain. Copy the key from the Mac that made earlier releases. A new one would cut off every installed copy."
    "$keys" --account "$account" >/dev/null
    key=$("$keys" --account "$account" -p)
fi
if [ "$old" = "$key" ]; then
    echo "Updates are already set up."
    exit 0
fi
[ -z "$old" ] || fail "The key in this Mac's keychain is not the one in Info.plist."

KEY=$key python3 - <<'P'
import os, re
p = "macos/Info.plist"
s = open(p, encoding="utf-8").read()
s, n = re.subn(r"(<key>SUPublicEDKey</key>\s*<string>)[^<]*(</string>)", lambda m: m[1] + os.environ["KEY"] + m[2], s)
assert n == 1
open(p, "w", encoding="utf-8").write(s)
P
git commit -q -m "Add the public key for updates" -- "$plist"
cat <<N
The update key is ready, and its public half is committed in $plist.

Back up the private half now, somewhere safe and private. Without it, installed
copies can never be updated again:

  "$keys" --account $account -x ~/Desktop/guiweazle-update-key

Store that file in a password manager, then delete it from the Desktop.
N
