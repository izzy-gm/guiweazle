#!/usr/bin/env python3
"""Writes src/formats/table.rs from the disk definitions of the installed gw.

Usage: make_formats.py    (run from the repository root, with a Python that can
import greaseweazle and with gw on the PATH)

Each f(...) line gives a format's name in the app, its disk size (3, 5, 8 or A for
any), the usual image extension, and how popular it is, which breaks ties between
formats with the same layout. New formats in gw are reported as "missing labels"."""
from greaseweazle.codec import codec
import re,subprocess
txt=subprocess.run(['gw','read','--help'],capture_output=True,text=True); txt=txt.stdout+txt.stderr
names=txt.split('FORMAT options:')[1].split('Supported')[0].split()
L={}
def f(k,label,size,ext,pop=0):L[k]=(label,size,ext,pop)
A='Any'
f('ibm.160','PC DOS 160 KB (single sided, 8 sectors)','5','img',3);f('ibm.180','PC DOS 180 KB (single sided)','5','img',4);f('ibm.320','PC DOS 320 KB (8 sectors)','5','img',5);f('ibm.360','PC DOS 360 KB','5','img',10)
f('ibm.720','PC DOS 720 KB','3','img',10);f('ibm.800','PC 800 KB','3','img',4);f('ibm.1200','PC DOS 1.2 MB','5','img',10);f('ibm.1440','PC DOS 1.44 MB','3','img',10);f('ibm.1680','PC 1.68 MB','3','img',4);f('ibm.dmf','PC 1.68 MB DMF (Microsoft install disks)','3','img',6);f('ibm.2880','PC DOS 2.88 MB','3','img',5);f('ibm.scan','Scan: list any IBM-style sectors','A','imd',0)
f('amiga.amigados','Amiga 880 KB','3','adf',10);f('amiga.amigados_hd','Amiga 1.76 MB (high density)','3','adf',8)
f('atarist.360','Atari ST 360 KB (single sided)','3','st',6);f('atarist.400','Atari ST 400 KB (single sided)','3','st',4);f('atarist.440','Atari ST 440 KB (single sided)','3','st',3);f('atarist.720','Atari ST 720 KB','3','st',8);f('atarist.800','Atari ST 800 KB','3','st',5);f('atarist.880','Atari ST 880 KB','3','st',5)
f('atari.90','Atari 8-bit 90 KB','5','img',6);f('atari.130','Atari 8-bit 130 KB','5','img',5)
f('commodore.1541','Commodore 64 / 1541','5','d64',10);f('commodore.1571','Commodore 128 / 1571 (double sided)','5','d71',7);f('commodore.1581','Commodore 1581 (3.5")','3','d81',8);f('commodore.cmd.fd2000.dd','CMD FD-2000 double density','3','d1m',2);f('commodore.cmd.fd2000.hd','CMD FD-2000 high density','3','d2m',2);f('commodore.cmd.fd4000.ed','CMD FD-4000 extra density','3','d4m',2)
f('apple2.appledos.140','Apple II DOS 3.3 (140 KB)','5','do',9);f('apple2.prodos.140','Apple II ProDOS (140 KB)','5','po',8);f('apple2.nofs.140','Apple II 140 KB (any file system)','5','do',7)
f('mac.400','Macintosh 400 KB','3','img',8);f('mac.800','Macintosh 800 KB','3','img',9)
f('acorn.dfs.ss','BBC Micro DFS 100 KB','5','ssd',7);f('acorn.dfs.ds','BBC Micro DFS 200 KB (double sided)','5','dsd',6);f('acorn.dfs.ss80','BBC Micro DFS 200 KB (80 track)','5','ssd',6);f('acorn.dfs.ds80','BBC Micro DFS 400 KB (80 track)','5','dsd',6)
f('acorn.adfs.160','Acorn ADFS S (160 KB)','5','ads',5);f('acorn.adfs.320','Acorn ADFS M (320 KB)','A','adm',5);f('acorn.adfs.640','Acorn ADFS L (640 KB)','A','adl',6);f('acorn.adfs.800','Acorn ADFS D/E (800 KB)','3','img',6);f('acorn.adfs.1600','Acorn ADFS F (1.6 MB)','3','img',6)
f('akai.800','Akai sampler 800 KB','3','img',4);f('akai.1600','Akai sampler 1.6 MB','3','img',4)
f('ensoniq.800','Ensoniq 800 KB','3','img',4);f('ensoniq.1600','Ensoniq 1.6 MB','3','img',4);f('ensoniq.mirage','Ensoniq Mirage','3','img',4);f('sci.prophet','Sequential Prophet sampler','3','img',2);f('gem.1600','GEM keyboard 1.6 MB','3','img',2)
f('coco.decb','Tandy CoCo Disk BASIC (35 track)','5','dsk',5);f('coco.decb.40t','Tandy CoCo Disk BASIC (40 track)','5','dsk',4)
f('coco.os9.40ss','Tandy CoCo OS-9 40 track single sided','5','dsk',3);f('coco.os9.40ds','Tandy CoCo OS-9 40 track double sided','5','dsk',3);f('coco.os9.80ss','Tandy CoCo OS-9 80 track single sided','A','dsk',3);f('coco.os9.80ds','Tandy CoCo OS-9 80 track double sided','A','dsk',3)
for t in(40,80):
  for s,w in(('ss','single'),('ds','double')):f(f'dragon.{t}{s}',f'Dragon {t} track {w} sided','5' if t==40 else 'A','img',2)
f('datageneral.2f','Data General 2F (8")','8','img',2);f('dec.rx01','DEC RX01 (8")','8','img',4);f('dec.rx02','DEC RX02 (8")','8','img',4);f('hp.mmfm.9885','HP 9885 (8")','8','img',2);f('hp.mmfm.9895','HP 9895 (8")','8','img',2)
f('eagle.ssqd.400','Eagle 400 KB','5','img',2);f('eagle.dsqd.800','Eagle 800 KB','5','img',2)
f('epson.qx10.320','Epson QX-10 320 KB','5','img',2);f('epson.qx10.396','Epson QX-10 396 KB','5','img',1);f('epson.qx10.399','Epson QX-10 399 KB','5','img',1);f('epson.qx10.400','Epson QX-10 400 KB','5','img',2);f('epson.qx10.booter','Epson QX-10 booter','5','img',1);f('epson.qx10.logo','Epson QX-10 Logo','5','img',1)
f('kaypro.ssdd.40','Kaypro II 200 KB','5','img',4);f('kaypro.dsdd.40','Kaypro 4 400 KB','5','img',4);f('kaypro.dsdd.80','Kaypro 800 KB','5','img',3)
for k,s in(('80','80 KB'),('160','160 KB'),('320','320 KB'),('640','640 KB')):f('luxor.'+k,'Luxor ABC '+s,'5','img',2)
f('luxor.1000.abcnet','Luxor ABC-net (8")','8','img',1);f('luxor.1000.data','Luxor ABC data (8")','8','img',1);f('luxor.1000.program','Luxor ABC program (8")','8','img',1)
for tp,t in(('100tpi','100 tpi'),('48tpi','48 tpi')):
  for s,w in(('ss','single'),('ds','double')):
    f(f'micropolis.{tp}.{s}',f'Micropolis {t} {w} sided','5','img',2);f(f'micropolis.{tp}.{s}.275',f'Micropolis {t} {w} sided (275-byte)','5','img',1)
for n in(32,33,36,37):f(f'mm1.os9.80dshd_{n}',f'MM/1 OS-9 high density ({n} sectors)','3','img',1)
f('msx.1d','MSX 180 KB','5','dsk',3);f('msx.2d','MSX 360 KB','5','dsk',3);f('msx.1dd','MSX 360 KB (single sided)','3','dsk',5);f('msx.2dd','MSX 720 KB','3','dsk',6)
for e in('fm','mfm'):
  for s,w in(('ss','single'),('ds','double')):f(f'northstar.{e}.{s}',f'North Star {"single" if e=="fm" else "double"} density, {w} sided','5','nsi',2)
f('occ1.sd','Osborne 1 single density','5','img',4);f('occ1.dd','Osborne 1 double density','5','img',4);f('olivetti.m20','Olivetti M20','5','img',3)
f('pc98.2d','PC-88/98 2D (320 KB)','5','img',4);f('pc98.2dd','PC-98 2DD (640 KB)','A','img',4);f('pc98.2hd','PC-98 / X68000 2HD (1.23 MB)','A','hdm',7);f('pc98.2hs','PC-98 / X68000 2HS (1.44 MB)','A','img',3);f('pc98.n88basic.hd','PC-98 N88-BASIC (1 MB)','A','img',4)
f('raw.125','Raw bitcells 125 kbit/s','A','hfe',0);f('raw.250','Raw bitcells 250 kbit/s','A','hfe',0);f('raw.500','Raw bitcells 500 kbit/s','A','hfe',0)
f('sega.sf7000','Sega SF-7000','3','sf7',3)
for k,l,s in(('1s80','80 KB single density','5'),('1s160','160 KB','5'),('1s320','320 KB','3'),('2s160','320 KB double sided','5'),('2s320','640 KB double sided','3')):f('thomson.'+k,'Thomson '+l,s,'fd',3)
f('tsc.flex.ssdd','TSC FLEX single sided','5','dsk',2);f('tsc.flex.dsdd','TSC FLEX double sided','5','dsk',2);f('xerox.860.ss','Xerox 860 single sided (8")','8','img',2);f('xerox.860.dssd','Xerox 860 double sided (8")','8','img',2)
f('zx.3dos.ss40','ZX Spectrum +3 / Amstrad PCW (180 KB)','A','img',3);f('zx.3dos.ds80','ZX Spectrum +3 (720 KB)','3','img',4)
for k,l in(('d80.ds80','Didaktik D80'),('fdd3000.ss40','Timex FDD 3000 (160 KB)'),('fdd3000.ds80','Timex FDD 3000 (640 KB)'),('kempston.ss40','Kempston Disc (200 KB)'),('kempston.ds80','Kempston Disc (800 KB)'),('opus.ss40','Opus Discovery (180 KB)'),('opus.ds80','Opus Discovery (720 KB)'),('plusd.ds80','DISCiPLE / +D (800 KB)'),('quorum.ds80','Quorum (800 KB)'),('rocky.ds80','Rocky (800 KB)'),('rocky.ss40','Rocky (single sided)'),('trdos.ds80','TR-DOS / Beta Disk (640 KB)'),('turbodrive.ds40','Turbodrive (40 track)'),('turbodrive.ds80','Turbodrive (80 track)'),('watford.ss40','Watford SP-DOS (40 track)'),('watford.ds80','Watford SP-DOS (80 track)')):
  f('zx.'+k,'ZX Spectrum '+l,'A','mgt' if 'plusd' in k else 'img',5 if 'trdos' in k or 'plusd' in k else 2)
miss=[n for n in names if n not in L];print('missing labels',miss,'unknown',[k for k in L if k not in names])
SZ={'3':'Three','5':'Five','8':'Eight','A':'Any'}
rows=[]
for n in names:
    lab,sz,ext,pop=L.get(n,(n,'A','img',0))
    try:d=codec.get_diskdef(n)
    except Exception as e:
        cy=40 if n.endswith('40') else 80;h=2 if '.ds' in n else 1
        rows.append((n,lab,sz,ext,pop,cy,h,0,300,0,'Sig::None'));print('no def',n);continue
    secs=size=0;rpm=300
    for c in range(d.cyls):
        for h in range(d.heads):
            t=d.track_map.get((c,h))
            if t is None:continue
            tr=t.mk_track(c,h);secs+=getattr(tr,'nsec',0) or 0
            if getattr(tr,'time_per_rev',0):rpm=round(60/tr.time_per_rev)
            try:size+=len(tr.get_img_track())
            except Exception:pass
    sig='Sig::None'
    t=d.track_map.get((2,0));tr=t.mk_track(2,0) if t else None
    k=type(tr).__name__
    if k=='IBMTrack_Fixed':
        S=tr.sectors;r=[s.idam.r for s in S];fm='FM' in str(tr.mode)
        sig=f"Sig::Ibm {{ fm: {str(fm and 'MFM' not in str(tr.mode)).lower()}, sectors: {len(r)}, first: {min(r)}, n: {S[0].idam.n}, cell_ns: {round(tr.clock*1e9)} }}"
    elif k.startswith('Amiga'):sig='Sig::Amiga { sectors: %d }'%tr.nsec
    elif k in('C64GCR','Apple2GCR','MacGCR'):sig='Sig::Gcr'
    elif k in('Micropolis','NorthStar','HPMMFM','DataGeneral'):sig='Sig::Special'
    rows.append((n,lab,sz,ext,pop,d.cyls,d.heads,secs,rpm,size,sig))
o='// Generated from the disk definitions shipped with the public-domain Greaseweazle host tools.\nuse super::{Format, Media, Sig};\n\npub static FORMATS: &[Format] = &[\n'
for n,lab,sz,ext,pop,cy,h,secs,rpm,size,sig in rows:
    o+='    Format { id: "%s", label: "%s", media: Media::%s, ext: "%s", weight: %d, cyls: %d, heads: %d, sectors: %d, rpm: %d, bytes: %d, sig: %s },\n'%(n,lab.replace('"','\\"'),SZ[sz],ext,pop,cy,h,secs,rpm,size,sig)
open('src/formats/table.rs','w').write(o+'];\n');print(len(rows),'formats')
