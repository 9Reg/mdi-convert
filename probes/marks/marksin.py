"""One marked page's input for render.c: page without marks, key, strokes in pixels and text fills. usage: marksin.py <37686 blob> <dpi> <W> <page.rgb> <page.diff> <out>
(page.rgb and page.diff from under.c). Records: u32 W, H, count; a mark = u32 kind (0 stroke, 1 filled box), points, colour, rop, f64 width, height, then f64 x, y."""
import sys,os,struct,re; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *; from packet import points; import text
def main(bf,dpi,W,rgb,diff,out):
    dpi=float(dpi); W=int(W); s=dpi/2540; u=open(rgb,'rb').read(); k=bytearray(u); o=[]
    for h in re.findall(rb'<HostedNode>(.*?)</HostedNode>',nodes(blob(open(bf,'rb').read())[2]['InkStream'])[1],re.S):
        for b,hb,M,(c,al),rtf,t in text.node(h):
            if al: o.append(struct.pack('<IIIIdd',1,2,c,al,0,0)+struct.pack('<4d',*(v*dpi/1000 for v in(b[0],b[1],b[0]+b[2],b[1]+b[3]))))
        for m in re.findall(rb'<InkStroke>base64:([^<]*)</InkStroke>',h):
            q=parse(base64.b64decode(m))
            for st in q['strokes']:
                A=points(st,len(q['desc'])); t=q['tr'][st['tr']]; a=q['attrs'][st['da']]
                o.append(struct.pack('<IIIIdd',0,st['n'],a.get('colorref',0),a['rop'],a['width']*s,a['height']*s)+b''.join(struct.pack('<dd',(x*t[0]+y*t[2]+t[4])*s,(x*t[1]+y*t[3]+t[5])*s) for x,y in zip(A[0],A[1])))
    for X,Y,a,b_,c_,r,g,b in struct.iter_unpack('<II6B',open(diff,'rb').read()): i=3*(Y*W+X); k[i:i+3]=bytes((r,g,b))
    open(out,'wb').write(struct.pack('<III',W,len(u)//3//W,len(o))+b''.join(o)+u+k)
if __name__=='__main__': main(*sys.argv[1:])
