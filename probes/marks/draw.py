"""Draw a page's ink (tag 37686) and compare with the key. A mark pixel of the key: blue 0 where the bilevel layer is white.
usage: draw.py <37686 blob> <rgb> <layer> <W> <dpi>"""
import sys,os,math,itertools; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *; from packet import points
def paths(blobf):
    for r,b in strokes(nodes(blob(open(blobf,'rb').read())[2]['InkStream'])[1]):
        q=parse(b)
        for s in q['strokes']:
            A=points(s,len(q["desc"])); m=q['tr'][s['tr']] if q['tr'] else (1,0,0,1,0,0); a=q['attrs'][s['da']]
            yield r,a,[(x*m[0]+y*m[2]+m[4],x*m[1]+y*m[3]+m[5]) for x,y in zip(A[0],A[1])]   # HIMETRIC
def fill(poly,W,H,out,cx=0.5,cy=0.5):
    """convex polygon, pixel (x,y) inside when (x+cx,y+cy) is, left/top edge in"""
    ys=[p[1] for p in poly]
    for y in range(max(0,math.ceil(min(ys)-cy)),min(H-1,math.floor(max(ys)-cy))+1):
        Y=y+cy; xs=[]
        for (x0,y0),(x1,y1) in zip(poly,poly[1:]+poly[:1]):
            if y0==y1:
                if y0==Y: xs+=[x0,x1]
            elif min(y0,y1)<=Y<=max(y0,y1): xs.append(x0+(x1-x0)*(Y-y0)/(y1-y0))
        if xs:
            a=math.ceil(min(xs)-cx); b=math.ceil(max(xs)-cx)-1
            for x in range(max(0,a),min(W-1,b)+1): out.add(y*W+x)
def hull(p):
    p=sorted(set(p)); 
    if len(p)<3: return p
    def half(q):
        h=[]
        for c in q:
            while len(h)>1 and (h[-1][0]-h[-2][0])*(c[1]-h[-2][1])-(h[-1][1]-h[-2][1])*(c[0]-h[-2][0])<=0: h.pop()
            h.append(c)
        return h[:-1]
    return half(p)+half(p[::-1])
def render(P,W,H,dpi,w=None,h=None,ro=None,cx=.5,cy=.5,ox=0,oy=0):
    out=set(); s=dpi/2540
    for r,a,pts in P:
        ww=a['width']*s if w is None else w; hh=a['height']*s if h is None else h
        q=[(x*s+ox,y*s+oy) for x,y in pts]
        if ro: q=[(ro(x),ro(y)) for x,y in q]
        for p0,p1 in zip(q,q[1:]+q[-1:]):
            c=[(p[0]+i*ww/2,p[1]+j*hh/2) for p in(p0,p1) for i in(-1,1) for j in(-1,1)]
            fill(hull(c),W,H,out,cx,cy)
    return out
def key(rgb,layer):
    k=open(rgb,'rb').read(); b=open(layer,'rb').read()
    return {i for i in range(len(b)) if not b[i] and k[3*i+2]==0},b
if __name__=='__main__':
    W=int(sys.argv[4]); K,b=key(*sys.argv[2:4]); H=len(b)//W; P=list(paths(sys.argv[1])); dpi=float(sys.argv[5])
    print('key mark pixels',len(K),'strokes',len(P))
    def t(name,**o):
        R={i for i in render(P,W,H,dpi,**o) if not b[i]}; print('%-34s drawn %d missing %d extra %d'%(name,len(R),len(K-R),len(R-K)),flush=True); return R
    fl=math.floor; rd=lambda v:math.floor(v+.5)
    for nm,o in {'float':{},'float c0':dict(cx=0,cy=0),'round pts':dict(ro=rd),'floor pts':dict(ro=fl),'round, 1x21':dict(ro=rd,w=1,h=21),'floor, 1x21':dict(ro=fl,w=1,h=21),'round, 1x20':dict(ro=rd,w=1,h=20),'float 1x21':dict(w=1,h=21),'float 1xh':dict(w=1)}.items(): t(nm,**o)
