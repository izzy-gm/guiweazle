#!/usr/bin/env python3
"""Draws the app icon: a floppy disk with a weasel's tail curling out of it.

Usage: make_icon.py <repository root>    (needs cairocffi)"""
import json, math, os, sys
import cairocffi as cairo


def rr(c, x, y, w, h, r):
    c.new_sub_path()
    c.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    c.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    c.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    c.arc(x + r, y + r, r, math.pi, 1.5 * math.pi)
    c.close_path()


def draw(n):
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, n, n)
    c = cairo.Context(s)
    c.scale(n / 1024, n / 1024)
    g = cairo.LinearGradient(0, 100, 0, 924)
    g.add_color_stop_rgb(0, .20, .235, .27)
    g.add_color_stop_rgb(1, .10, .12, .145)
    rr(c, 100, 100, 824, 824, 186)
    c.set_source(g)
    c.fill()
    # disk body, with the clipped corner of a 3.5" floppy
    c.new_path()
    c.move_to(262, 250)
    c.line_to(700, 250)
    c.line_to(774, 324)
    c.line_to(774, 774)
    c.line_to(250, 774)
    c.line_to(250, 262)
    c.close_path()
    c.set_line_join(cairo.LINE_JOIN_ROUND)
    c.set_line_width(36)
    c.set_source_rgb(.93, .94, .95)
    c.stroke_preserve()
    c.fill()
    # shutter
    rr(c, 372, 232, 260, 170, 14)
    c.set_source_rgb(.36, .41, .46)
    c.fill()
    rr(c, 540, 258, 52, 118, 10)
    c.set_source_rgb(.93, .94, .95)
    c.fill()
    # label with three flux tracks
    rr(c, 312, 488, 400, 304, 20)
    c.set_source_rgb(.14, .165, .19)
    c.fill()
    c.set_line_cap(cairo.LINE_CAP_ROUND)
    c.set_line_width(20)
    for y, col in ((570, (.30, .72, .51)), (640, (.89, .75, .31)), (710, (.36, .61, .84))):
        c.set_source_rgb(*col)
        c.move_to(360, y)
        c.line_to(500, y)
        c.stroke()
    # tail
    c.set_source_rgb(.94, .63, .29)
    c.set_line_width(74)
    c.move_to(584, 712)
    c.curve_to(760, 760, 850, 640, 760, 560)
    c.curve_to(700, 505, 640, 560, 676, 606)
    c.stroke()
    return s


root = sys.argv[1]
draw(256).write_to_png(os.path.join(root, "assets/icon-256.png"))
d = os.path.join(root, "macos/Assets.xcassets/AppIcon.appiconset")
os.makedirs(d, exist_ok=True)
images = []
for pt in (16, 32, 128, 256, 512):
    for k in (1, 2):
        f = "icon_%d@%dx.png" % (pt, k)
        draw(pt * k).write_to_png(os.path.join(d, f))
        images.append({"filename": f, "idiom": "mac", "scale": "%dx" % k, "size": "%dx%d" % (pt, pt)})
json.dump({"images": images, "info": {"author": "xcode", "version": 1}}, open(os.path.join(d, "Contents.json"), "w"), indent=2)
json.dump({"info": {"author": "xcode", "version": 1}}, open(os.path.join(root, "macos/Assets.xcassets/Contents.json"), "w"), indent=2)
