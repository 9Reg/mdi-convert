"""Ink Serialized Format reader (SOURCES S60), only what MODI's streams use; unknown tags raise."""
import struct,sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
class Bad(Exception): pass
def mbe(b,i):
    v=s=0
    while True:
        if i>=len(b) or s>35: raise Bad('mbe')
        c=b[i]; i+=1; v|=(c&127)<<s; s+=7
        if c<128: return v,i
def smbe(b,i):
    v,i=mbe(b,i); return (-(v>>1) if v&1 else v>>1),i
def attrs(b):
    i=0;o={}
    while i<len(b):
        t,i=mbe(b,i)
        if t==87: o['rop']=struct.unpack_from('<I',b,i)[0]; i+=4; continue
        nm={67:'style',68:'colorref',69:'width',70:'height',71:'tip',72:'flags',80:'transparency',73:'cursor'}.get(t)
        if t==27:   # TAG_MANTISSA: size, algorithm, data: fraction of the attribute before
            n,i=mbe(b,i); o['mantissa after '+last]=b[i:i+n+1].hex(); i+=n+1; continue
        if not nm: raise Bad('attr %d'%t)
        o[nm],i=mbe(b,i); last=nm
    return o
def parse(b):
    """-> dict: size, attrs[], desc (packet property tags), metrics raw, transforms[], strokes[{n,raw,da,tr}], ids"""
    v,i=mbe(b,0); n,i=mbe(b,i)
    if v or i+n!=len(b): raise Bad('header %d %d %d'%(v,n,len(b)-i))
    R=dict(size=None,attrs=[],desc=[],metrics=[],tr=[],strokes=[],ids=None,rect=None); da=tr=0
    def floats(k):
        nonlocal i
        f=struct.unpack_from('<%df'%k,b,i); i+=4*k; return f
    while i<len(b):
        t,i=mbe(b,i)
        if t==29: n,i=mbe(b,i); w,j=smbe(b,i); h,j=smbe(b,j); R['size']=(w,h); i+=n
        elif t==0: n,i=mbe(b,i); i+=n
        elif t==3: n,i=mbe(b,i); R['attrs'].append(attrs(b[i:i+n])); i+=n
        elif t==2:
            n,i=mbe(b,i); e=i+n
            while i<e: n,i=mbe(b,i); R['attrs'].append(attrs(b[i:i+n])); i+=n
        elif t==5: n,i=mbe(b,i); R['desc']=list(b[i:i+n]); i+=n
        elif t==25: n,i=mbe(b,i); R['metrics']=b[i:i+n]; i+=n
        elif t==16: R['tr'].append(floats(6))
        elif t==17: a,=floats(1); R['tr'].append((a,0,0,a,0,0))
        elif t==18: a,d=floats(2); R['tr'].append((a,0,0,d,0,0))
        elif t==20: x,y=floats(2); R['tr'].append((1,0,0,1,x,y))
        elif t==21: a,d,x,y=floats(4); R['tr'].append((a,0,0,d,x,y))
        elif t==30: n,i=mbe(b,i); R['ids']=b[i:i+n+1].hex(); i+=n
        elif t==9: da,i=mbe(b,i)
        elif t==23: tr,i=mbe(b,i)
        elif t==10:
            n,i=mbe(b,i); e=i+n; c,i=mbe(b,i); R['strokes'].append(dict(n=c,raw=b[i:e],da=da,tr=tr)); i=e
        else: raise Bad('tag %d at %d'%(t,i))
    return R
if __name__=='__main__':
    import sys
    from ink import *
    for f in sys.argv[1:]:
        h,n,st=blob(open(f,'rb').read()); p,x,t=nodes(st['InkStream'])
        for r,b in strokes(x):
            try:
                q=parse(b); print(r,q['size'],q['attrs'],q['desc'],q['metrics'].hex(),q['tr'],[(s['n'],len(s['raw'])) for s in q['strokes']],q['ids'])
            except Bad as e: print('BAD',e,b[:60].hex())
