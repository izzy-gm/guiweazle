# Shared by the update scripts. Fetches Sparkle and finds its tools.
# shellcheck shell=sh disable=SC2034
fail() { printf '\nerror: %s\n' "$1" >&2; exit 1; }
packages=target/SourcePackages
account=guiweazle # the name of the signing key in the login keychain
mkdir -p target
xcodebuild -resolvePackageDependencies -project GUIWeazle.xcodeproj -scheme GUIWeazle \
    -clonedSourcePackagesDirPath "$packages" -onlyUsePackageVersionsFromResolvedFile >target/packages.log 2>&1 \
    || { cat target/packages.log; fail "Sparkle could not be downloaded."; }
tool() { find "$packages/artifacts" -type f -path "*/bin/$1" 2>/dev/null | head -1; }
sign=$(tool sign_update)
keys=$(tool generate_keys)
[ -n "$sign" ] && [ -n "$keys" ] || fail "Sparkle's tools are missing from $packages."
