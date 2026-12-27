#!/usr/bin/env python3
"""Prints the update feed for one installer. Used by release.sh.

Usage: appcast.py <disk image>, with SIGNED, VERSION, BUILD, WEB and NOTES set."""
import os, re, sys
from email.utils import formatdate
from xml.sax.saxutils import escape

e, dmg = os.environ, sys.argv[1]
signature = re.search(r'sparkle:edSignature="([^"]+)"', e["SIGNED"])
length = re.search(r'length="(\d+)"', e["SIGNED"])
if not signature or not length or int(length[1]) != os.path.getsize(dmg):
    sys.exit("error: Sparkle could not sign the update: " + e["SIGNED"][:300])
root = os.path.dirname(os.path.abspath(__file__))
target = re.search(r"MACOSX_DEPLOYMENT_TARGET = ([\d.]+)", open(os.path.join(root, "Config.xcconfig")).read())[1]
print(f"""<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>GUIWeazle</title>
    <item>
      <title>{e["VERSION"]}</title>
      <pubDate>{formatdate()}</pubDate>
      <sparkle:version>{e["BUILD"]}</sparkle:version>
      <sparkle:shortVersionString>{e["VERSION"]}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>{target}</sparkle:minimumSystemVersion>
      <sparkle:fullReleaseNotesLink>{e["WEB"]}/releases</sparkle:fullReleaseNotesLink>
      <description sparkle:format="markdown">{escape(e["NOTES"].strip())}</description>
      <enclosure url="{e["WEB"]}/releases/download/v{e["VERSION"]}/{os.path.basename(dmg)}" length="{length[1]}" type="application/octet-stream" sparkle:edSignature="{signature[1]}"/>
    </item>
  </channel>
</rss>""")
