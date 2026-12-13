"""Do the text notes fit their boxes? Tahoma 9 pt, greedy wrap at spaces inside HostedBoundingRect less a side margin, lines against the box's height; counts
and sizes only, never text. usage: PYTHONPATH=<fontTools> python3 -B notefit.py <Tahoma.ttf> <file.mdi>..."""
import sys,os,re; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from fontTools.ttLib import TTFont
from cover import load
from ink import *
import text
f=TTFont(sys.argv[1]); cm=f.getBestCmap(); hm=f['hmtx']; em=f['head'].unitsPerEm; O=f['OS/2']; h=f['hhea']
print('em',em,'hhea',h.ascent,h.descent,h.lineGap,'win',O.usWinAscent,O.usWinDescent,'line at 9 pt, 1/1000 inch: %.1f'%((O.usWinAscent+O.usWinDescent)/em*9/72*1000))
def plain(rtf):
    """body text of the one RTF shape seen; a paragraph per \\par; anything else stops"""
    out=[[]]; skip=[False]
    for m in text.TOK.finditer(rtf):
        if m[4]==b'{': skip.append(skip[-1])
        elif m[4]: skip.pop()
        elif m[1]:
            if m[1] in(b'fonttbl',b'colortbl',b'generator'): skip[-1]=True
            elif m[1]==b'par' and not skip[-1]: out.append([])
        elif m[0][:2]==b"\\'":
            if not skip[-1]: out[-1].append(bytes([int(m[0][2:],16)]).decode('cp1252'))
        elif m[3]:
            if m[3]==b'*': skip[-1]=True
            else: raise ValueError('symbol')
        elif m[5] and not skip[-1]: out[-1].append(m[5].decode('cp1252'))
    P=[''.join(p) for p in out]
    return P[:-1] if P[-1]=='' else P
wd=lambda s:sum(hm[cm.get(ord(c),'.notdef')][0] for c in s)/em*125   # 9/72 inch = 125 units
def wrap(p,w):
    n=1; x=0.; long=0
    for t in re.findall(r'\S+|\s+',p):
        v=wd(t)
        if t.isspace(): x+=v; continue
        if x and x+v>w: n+=1; x=0.
        if v>w: long+=1
        x+=v
    return n,long
N=[]
for a in sys.argv[2:]:
    d,I,R=load(a)
    for o,T,ints in I:
        if 37686 not in T: continue
        ty,c,p,s=T[37686]
        for q in re.findall(rb'<HostedNode>(.*?)</HostedNode>',nodes(blob(d[p:p+s])[2]['InkStream'])[1],re.S):
            for b,hb,M,_,rtf,tail in text.node(q): N.append((hb,plain(rtf)))
miss=sum(ord(c) not in cm for hb,P in N for p in P for c in p)
print('notes',len(N),'paragraphs',sum(len(P) for _,P in N),'empty',sum(p=='' for _,P in N for p in P),'characters',sum(len(p) for _,P in N for p in P),'not in the font',miss)
for lh in(125,151):
    for mx in(0,10,20,30,40,50,72,100):
        L=[(sum(wrap(p,hb[2]-2*mx)[0] for p in P),sum(wrap(p,hb[2]-2*mx)[1] for p in P),len(P),hb) for hb,P in N]
        print('line',lh,'side margin',mx,'notes wrapped beyond their paragraphs',sum(l>n for l,_,n,_ in L),'with a word wider than the box',sum(g>0 for _,g,_,_ in L),'| lines fit the height, top margin 0 / 10 / 20 / 30:',[sum(l*lh+t<=hb[3] for l,_,n,hb in L) for t in(0,10,20,30)])
print('one-paragraph notes: height less one line of 151:',sorted(hb[3]-151 for hb,P in N if len(P)==1 and wrap(P[0],hb[2])[0]==1))
print('... width less the text width:',sorted(round(hb[2]-wd(P[0])) for hb,P in N if len(P)==1 and wrap(P[0],hb[2])[0]==1))
