"""Held-out end test of blc.c on 34718 pages of files whose content is not in test-media. Prints counts only.
usage: held34718.py <blc binary> <list.tsv: n34718, n34720, pages, path> <test-media> <work dir>"""
import sys,os,glob,hashlib,struct,subprocess,re
sys.path.insert(0,os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','ptc-34720')); sys.path.insert(0,os.environ.get('MDIWALK','.'))
from mdiwalk import pages
blc,lst,media,work=sys.argv[1:5]
seen={hashlib.sha256(open(f,'rb').read()).digest() for f in glob.glob(media+'/*.mdi')}
nf=np_=ok=unread=dup=geo=0; modes=[0]*4; bad=[]
for i,l in enumerate(open(lst)):
    n,_,_,p=l.rstrip('\n').split('\t',3)
    if n=='0': continue
    try: d=subprocess.run(['cat',p],capture_output=True,timeout=120,check=True).stdout
    except Exception: unread+=1; continue
    g=hashlib.sha256(d).digest()
    if g in seen: dup+=1; continue
    seen.add(g); nf+=1; t=os.path.join(work,'held.tmp'); open(t,'wb').write(d)
    for pg in pages(t):
        if (pg['tags'].get(259) or [0])[0]!=34718 or not pg['strips']: continue
        o,ln=pg['strips'][0]; W=pg['tags'][256][0]; H=pg['tags'][257][0]; np_+=1
        if not(0<W<20000 and 0<H<20000): geo+=1; continue
        r=os.path.join(work,'held.raw'); open(r,'wb').write(struct.pack('<III',W,H,ln)+d[o:o+ln]+bytes(W*H))
        out=subprocess.run([blc,r,'PERCTX=1','QI=-1','VERB=3'],capture_output=True,text=True,timeout=300).stdout.splitlines()[-1]
        m=re.search(r'end (\d+) of (\d+), modes (\d+) (\d+) (\d+) (\d+)',out); ok+=m[1]==m[2]
        for k in range(4): modes[k]+=int(m[3+k])
        if m[1]!=m[2]: bad.append((i,pg['index'],W,H,m[1],m[2]))
for x in ('held.tmp','held.raw'):
    if os.path.exists(os.path.join(work,x)): os.remove(os.path.join(work,x))
print('new files',nf,'same as test-media or repeated',dup,'unreadable',unread,'pages',np_,'end exact',ok,'bad geometry',geo,'modes 00 01 10 11',modes); print('failing (list line, page, W, H, end, length)',bad[:20])
