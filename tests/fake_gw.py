#!/usr/bin/env python3
"""A stand-in for `gw` with a pretend Greaseweazle, drive and floppy.

Hardware commands are simulated. File work is passed to the real gw, so output
and data are genuine. Configure it with environment variables:

  REAL_GW       path to the real gw program
  FAKE_DISK     SCP file holding the pretend floppy (one entry per logical track)
  FAKE_STEP     2 when a 40-track disk sits in an 80-track drive
  FAKE_RPM      drive speed, 300 or 360
  FAKE_TRACKS   tracks the drive can reach, 40 or 80
  FAKE_UNIT     which drive position answers (default A)
  FAKE_UNDER    SCP file for the underside, a disk of its own that is meant to be turned over
  FAKE_SLOW     seconds to wait per track line
  FAKE_DAMAGE   weak spots, such as "5.0@3=0.8;7.1=1": track 5 side 0 loses its fourth
                ninth in 80% of turns, and track 7 side 1 never reads anywhere
  FAKE_PHASE    how far into a turn the index is, 0 to 1. Disks written by different drives vary
  FAKE_BESIDE   1 when double-stepped tracks read without damage half a track over
  FAKE_SILENT   1 for a drive that sends no signal
  FAKE_LOG      file that gets a line for every device reset
  FAKE_FAIL     file; while it exists, every read fails
"""
import os, random, re, struct, subprocess, sys, tempfile, time

E = os.environ
REAL, DISK = E.get("REAL_GW", "gw"), E.get("FAKE_DISK", "")
STEP, RPM = int(E.get("FAKE_STEP", "1")), float(E.get("FAKE_RPM", "300"))
PHASE = float(E.get("FAKE_PHASE", "0"))
REACH, UNIT = int(E.get("FAKE_TRACKS", "80")), E.get("FAKE_UNIT", "A")
SLOW = float(E.get("FAKE_SLOW", "0"))
WEAK = [(tuple(map(int, k.partition("@")[0].split("."))), int(k.partition("@")[2] or -1), float(v)) for k, _, v in (x.partition("=") for x in E.get("FAKE_DAMAGE", "").split(";") if x)]
STATE = os.path.join(tempfile.gettempdir(), "fake_gw_head_%s" % E.get("FAKE_ID", "0"))


def say(*a):
    print(*a, file=sys.stderr, flush=True)


def opt(args, name, default=None):
    for i, a in enumerate(args):
        if a == name and i + 1 < len(args):
            return args[i + 1]
        if a.startswith(name + "="):
            return a.split("=", 1)[1]
    return default


def damage(v, spots):
    """Smears parts of one turn. Different turns lose different parts, as on a weak disk."""
    lost = [s for s in (range(9) if spots[0] < 0 else [spots[0]]) if random.random() < spots[1]]
    n = len(v)
    for s in lost:
        a, b = n * s // 9 + n // 30, n * (s + 1) // 9 - n // 60
        new = [random.randint(60, 340) for _ in range(a, b)]
        # The disk turns at the same speed, so what follows must stay where it was.
        k = sum(v[a:b]) / sum(new)
        v[a:b] = [max(1, round(x * k)) for x in new]
    return v


def physical(out, want, shift=0):
    """Rewrites the pretend floppy as this drive would see it, with the head off by `shift`."""
    d = open(DISK, "rb").read()
    hdr, body = bytearray(d[:688]), bytearray()
    offs = struct.unpack("<168I", d[16:688])
    struct.pack_into("<168I", hdr, 16, *([0] * 168))
    hdr[10] = 0  # both heads present
    revs, tick = d[5], 25e-6 * (d[11] + 1)
    turn = 60000.0 / RPM
    rnd = random.Random(1)
    under = open(E["FAKE_UNDER"], "rb").read() if E.get("FAKE_UNDER") else b""
    under_offs = struct.unpack("<168I", under[16:688]) if under else ()
    top = d
    for j in range(168):
        cyl, head = j // 2, j % 2
        if cyl not in want:
            continue
        # Past its last track the head just stays where it is.
        at = min(cyl + shift, REACH + 2)
        i = at // STEP * 2 + head
        beside = STEP == 2 and at % 2 and E.get("FAKE_BESIDE")
        o = offs[i] if (at % STEP == 0 or beside) and i < 168 else 0
        weak = [w[1:] for w in WEAK if w[0] == (at // STEP, head) and not beside]
        d = top
        # The lower head is four tracks further in, and sees that disk running backwards.
        if under and head:
            c = (at + 8) // STEP
            d, o = under, under_offs[c * 2] if 0 <= at and (at + 8) % STEP == 0 and c < 84 else 0
        table, data = b"", b""
        for r in range(revs):
            if o:
                t, n, q = struct.unpack("<3I", d[o + 4 + 12 * r:o + 16 + 12 * r])
                k = turn / (t * tick)
                v = struct.unpack(">%dH" % n, d[o + q:o + q + 2 * n])
                if d is under:
                    v = v[::-1]
                if abs(k - 1) > 0.02:
                    v = [max(1, round(x * k)) if x else 0 for x in v]
                # Damage belongs to a spot on the track, so it comes before turning the disk.
                for w in weak:
                    v = damage(list(v), w)
                if PHASE:
                    at = int(len(v) * PHASE)
                    v = list(v[at:]) + list(v[:at])
            else:
                # An unrecorded track reads as noise.
                k, t, v = 1, turn / tick, []
                left = t
                while left > 0:
                    v.append(int(rnd.uniform(1.0, 9.0) * 40))
                    left -= v[-1]
            table += struct.pack("<3I", round(t * k), len(v), 4 + 12 * revs + len(data))
            data += struct.pack(">%dH" % len(v), *v)
        struct.pack_into("<I", hdr, 16 + 4 * j, len(hdr) + len(body))
        body += b"TRK" + bytes([j]) + table + data
    open(out, "wb").write(bytes(hdr + body))


def wanted(spec):
    """Physical cylinders named by a track list such as c=0-3,20:h=0-1:step=2."""
    f = dict(p.split("=", 1) for p in (spec or "c=0-81").split(":") if "=" in p)
    out = set()
    for part in f.get("c", "0-81").split(","):
        lo, _, hi = part.partition("-")
        out.update(int(f.get("step", 1)) * c for c in range(int(lo), int(hi or lo) + 1))
    return out


def relay(cmd):
    p = subprocess.Popen(cmd, stderr=subprocess.PIPE, text=True)
    for l in p.stderr:
        if not l.startswith("Converting"):
            say(l.rstrip("\n"))
        if SLOW and l.startswith("T"):
            time.sleep(SLOW)
    return p.wait()


def main():
    a = sys.argv[1:]
    cmd = a[0] if a else ""
    if cmd not in ("info", "rpm", "seek", "pin", "read", "write", "erase", "bandwidth", "reset") or "--help" in a:
        return subprocess.call([REAL] + a)
    if cmd == "reset":
        if E.get("FAKE_LOG"):
            open(E["FAKE_LOG"], "a").write("reset\n")
        return 0
    if cmd == "info":
        say("Host Tools: 1.23\nDevice:\n  Port:     /dev/cu.usbmodem0001\n  Model:    Greaseweazle V4.1\n  MCU:      AT32F403A, 216MHz, 224kB SRAM\n  Firmware: 1.6\n  Serial:   GW0000\n  USB:      Full Speed (12 Mbit/s), 128kB Buffer")
        return 0
    if opt(a, "--drive", "A") != UNIT:
        say("Command Failed: %s: %s" % (("Seek", "Track 0 not found") if cmd != "rpm" else ("GetFluxStatus", "No Index")))
        return 0
    if E.get("FAKE_FAIL") and os.path.exists(E["FAKE_FAIL"]):
        say("Command Failed: GetFluxStatus: No Index")
        return 0
    if cmd == "rpm":
        if not DISK:
            say("Command Failed: GetFluxStatus: No Index")
        for _ in range(int(opt(a, "--nr", "1")) if DISK else 0):
            say("Rate: %.3f rpm ; Period: %.3f ms" % (RPM * 1.0004, 60000 / RPM))
        return 0
    if cmd == "seek":
        want = int(a[-1])
        try:
            believed, real = map(int, open(STATE).read().split())
        except (OSError, ValueError):
            believed = real = 0
        real = min(max(real + want - believed, 0), REACH + 3)
        open(STATE, "w").write("%d %d" % (want, real))
        return 0
    if cmd == "pin":
        real = int(open(STATE).read().split()[1])
        say("Pin 26 is %s" % ("Low (0v)" if real == 0 else "High (5v)"))
        return 0
    if cmd in ("write", "erase"):
        for c in range(80):
            for h in range(2):
                say("T%d.%d: %s Track" % (c, h, "Writing" if cmd == "write" else "Erasing"))
                time.sleep(SLOW)
        if cmd == "write":
            say("All tracks verified")
        return 0
    if E.get("FAKE_SILENT"):
        for c in range(80):
            say("T%d.0: Raw Flux (0 flux in 0.00ms)" % c)
            time.sleep(0.2)
        return 0
    with tempfile.TemporaryDirectory() as tmp:
        p = os.path.join(tmp, "p.scp")
        out, fmt, tr = a[-1], opt(a, "--format"), opt(a, "--tracks")
        # convert would apply an offset to its output as well, so it is handled here.
        shift = re.search(r":h0\.off=([+-]\d+)", tr or "")
        tr = re.sub(r":h[01]\.off=[+-]\d+", "", tr) if tr else tr
        physical(p, wanted(tr), int(shift[1]) if shift else 0)
        say("Reading %s revs=%s" % (tr, opt(a, "--revs", "2")))
        back = ["--reverse"] if "--reverse" in a else []
        extra = back + (["--format", fmt] if fmt else []) + (["--tracks", tr] if tr else [])
        if fmt and "--raw" in a:
            rc = relay([REAL, "convert"] + extra + [p, os.path.join(tmp, "x.img")])
            quiet = subprocess.run([REAL, "convert"] + back + ["--tracks", tr, p, out], capture_output=True)
            return rc or quiet.returncode
        return relay([REAL, "convert"] + extra + [p, out])


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(1)
