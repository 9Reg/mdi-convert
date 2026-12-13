"""One RGB LZW page of a key TIFF -> raw RGB file. usage: keypage.py <tif> <page> <out.rgb>; refuses anything else."""
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cover import load
def lzw(d):
    out=bytearray(); tab=[]; w=9; acc=nb=0; prev=None
    def reset():
        return [bytes([i]) for i in range(256)]+[b'',b'']
    tab=reset()
    for c in d:
        acc=(acc<<8)|c; nb+=8
        while nb>=w:
            k=(acc>>(nb-w))&((1<<w)-1); nb-=w; acc&=(1<<nb)-1
            if k==257: return bytes(out)
            if k==256: tab=reset(); w=9; prev=None; continue
            if prev is None: e=tab[k]
            else:
                e=tab[k] if k<len(tab) else prev+prev[:1]
                if k>len(tab): raise ValueError('lzw')
                tab.append(prev+e[:1])
            out+=e; prev=e
            n=len(tab); w=9 if n<511 else 10 if n<1023 else 11 if n<2047 else 12
    return bytes(out)
def page(tif,n):
    d,I,R=load(tif); o,T,ints=I[n]; W,H=ints(256)[0],ints(257)[0]
    if ints(259)!=[5] or ints(262)!=[2] or ints(277)!=[3]: raise ValueError('not RGB LZW')
    pred=(ints(317) or [1])[0]; out=bytearray(); rps=(ints(278) or [H])[0]
    for so,sl in zip(ints(273),ints(279)):
        s=bytearray(lzw(d[so:so+sl]))
        if pred==2:
            for r in range(0,len(s),W*3):
                for i in range(r+3,min(r+W*3,len(s))): s[i]=(s[i]+s[i-3])&255
        out+=s
    if len(out)<W*H*3: raise ValueError('short %d'%len(out))
    return W,H,bytes(out[:W*H*3])
if __name__=='__main__':
    W,H,b=page(sys.argv[1],int(sys.argv[2])); open(sys.argv[3],'wb').write(b); print(W,H,len(b))
