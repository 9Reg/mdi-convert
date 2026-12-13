# Raster words that hold nothing to draw. `layer.py SHAREDIR`. Counts only.
import os, sys, struct, zlib, re; sys.dont_write_bytecode = True
H = os.path.dirname(os.path.abspath(__file__)); sys.path[:0] = [os.path.join(H, '../vector-decode'), os.path.join(H, '../vector-text')]
import pages; S = sys.argv[1] + '/'
ctl=set(); hz=0; hzp=set(); wz=0; both=0; nc=0
for fi in range(448):
    d=open(S+'%03d.mdi'%fi,'rb').read()
    for pi,t in enumerate(pages.ifds(d)):
        if 37681 not in t or 37679 not in t or t.get(259)==(34719,): continue
        a,l=t[37679]; s=d[a:a+l]; L,=struct.unpack_from('<I',s,2); tx=s[6:6+L].rstrip(b'\0').decode('utf-8')
        for x in re.split('[ \n\r]+',tx):
            if x and not any(c>=' ' for c in x): nc+=1; ctl.add((fi,pi))
        o,n=t[37681]; z=zlib.decompressobj().decompress(d[o+20:o+n]); W,=struct.unpack_from('<I',z,84)
        Ln,=struct.unpack_from('<I',z,96); nf,=struct.unpack_from('<H',z,108); q=110+6*nf; K=tx.count('\r')
        q+=K*17+Ln*8+Ln*4; g=struct.unpack_from('<'+'hH'*W,z,q); g2=struct.unpack_from('<'+'hH'*W,z,q+4*W)
        for a1,b1 in zip(g[1::2],g2[1::2]):
            wz+=a1==0; hz+=b1==0; both+=a1==0 and b1==0
            if b1==0: hzp.add((fi,pi))
print('raster words only controls',nc,len(ctl),'height 0',hz,len(hzp),'width 0',wz,'both',both)
