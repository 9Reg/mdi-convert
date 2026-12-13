# Run of 0001 3a's cmap order and symbol table: cmap directories, Liberation coverage, the share's Symbol and Wingdings codes (counts). symbols.py: run in a folder with dl/ (S79) and lib/ (Liberation).
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cmap import *
sy=sorted({int(l.split('\t')[1],16) for l in open('dl/symbol.txt') if l[0]!='#' and l.strip()})
for p in ('/System/Library/Fonts/Symbol.ttf','/System/Library/Fonts/Supplemental/Wingdings.ttf'):
    b=open(p,'rb').read(); ss=subs(b); print(p.split('/')[-1],[x[:3] for x in ss])
    for a,e,f,o in ss:
        m=cmap(b,o); print((a,e,f),len(m),'low',len([c for c in sy if c in m]),'F000',len([c for c in sy if 0xf000+c in m]),'missing low',[hex(c) for c in sy if c not in m][:12],[hex(c) for c in (0x6c,0x6e,0x8c) if c in m or 0xf000+c in m])
cp=[bytes([i]).decode('cp1252') for i in range(32,256) if i not in (0x7f,0x81,0x8d,0x8f,0x90,0x9d)]; mr=[bytes([i]).decode('mac_roman') for i in range(128,256)]
L={}
for p in sorted(glob.glob('lib/*.ttf')):
    b=open(p,'rb').read(); m=cmap(b,[o for a,e,f,o in subs(b) if (a,e)==(3,1)][0]); L[p]=m
print('cp1252 lacking',{hex(ord(c)) for c in cp for m in L.values() if ord(c) not in m},'mac',{hex(ord(c)) for c in mr for m in L.values() if ord(c) not in m})
import os
n=set()
for l in open('dl/symbol.txt'):
    if l[0]!='#' and l.strip():
        u,c=l.split('\t')[:2]
        if all(int(u,16) in m for m in L.values()): n.add(int(c,16))
print('symbol codes drawn',len(n),'of',len(sy))
sys.path[:0]=[os.path.expanduser('~/Dev/mdi-convert/.claude/worktrees/spec/probes/vector-decode'),os.path.expanduser('~/Dev/mdi-convert/.claude/worktrees/spec/probes/vector-text')]
import pages; from txt import text
from collections import Counter
C=Counter();R=Counter();ok=Counter()
for fi in range(448):
    for pi,t,h,e,un in pages.pages(os.path.expanduser('~/Dev/mdi-convert/test-media/share/%03d.mdi')%fi):
        for x in text(e):
            f=x[4]
            if not x[1] or not f or f['face'].lower() not in('symbol','wingdings'): continue
            k=f['face'].lower(); cs=[c&255 for c in x[1]]; R[k]+=1
            for c in cs: C[k,'%02X'%c]+=1
            w={0x20,0x6c,0x6e,0x9e,0x9f,0xa7}
            ok[k]+=all(c in (n if k=='symbol' else w) for c in cs)
print(dict(R),dict(ok)); print({k:v for k,v in sorted(C.items())}); print('symbol codes not drawn',{k[1]:v for k,v in C.items() if k[0]=='symbol' and int(k[1],16) not in n})
