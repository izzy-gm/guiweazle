#!/bin/sh
# Run by the "Installer" scheme in Xcode: puts GUIWeazle in a disk image.
#
# Uses the notarized copy at dist/GUIWeazle.app when there is one, which is what
# a public release needs. Otherwise it packs the app Xcode has just built.
set -eu
cd "$SRCROOT"
mkdir -p dist

app=dist/GUIWeazle.app
if [ -d "$app" ]; then
    codesign --verify --deep --strict "$app"
    if ! xcrun stapler validate "$app" >/dev/null 2>&1; then
        echo "warning: dist/GUIWeazle.app is not notarized, so other Macs will block it."
    fi
else
    app="$BUILT_PRODUCTS_DIR/GUIWeazle.app"
    echo "warning: packing a local build. Export a notarized app to dist/ before sharing the installer."
fi

version=$(/usr/libexec/PlistBuddy -c "Print CFBundleShortVersionString" "$app/Contents/Info.plist")
case "$(lipo -archs "$app/Contents/MacOS/GUIWeazle")" in
    *arm64*x86_64* | *x86_64*arm64*) kind=universal ;;
    arm64) kind=apple-silicon ;;
    *) kind=intel ;;
esac

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/GUIWeazle.app"
ln -s /Applications "$stage/Applications"
out="dist/GUIWeazle-$version-$kind.dmg"
hdiutil create -volname "GUIWeazle $version" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$out"
(cd dist && shasum -a 256 "$(basename "$out")" > "$(basename "$out").sha256")
echo "note: made $out"
