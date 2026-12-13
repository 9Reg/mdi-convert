import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages,struct,zlib
from collections import Counter,defaultdict
raw=defaultdict(list); cmpd=defaultdict(list)
for fi,pi,t,h,z in pages.load(sys.argv[1]):
    e=zlib.decompress(z);p=0
    while p<len(e):
        ty,sz=struct.unpack_from('<II',e,p); r=e[p:p+sz]; p+=sz
        if ty==81:
            xd,yd,xs,ys,cx,cy,ob,cb,oi,ci,us,rop,dw,dh=struct.unpack_from('<6i6I2i',r,24)
            if rop!=0xcc0020: continue
            w,hh=struct.unpack_from('<2i',r,ob+4); bc=struct.unpack_from('<H',r,ob+14)[0]
            raw[h[3],81,bc].append((ci,w,hh))
        elif ty==77:
            rop=struct.unpack_from('<I',r,40)[0]; ob,cb,oi,ci=struct.unpack_from('<4I',r,84)
            w,hh=struct.unpack_from('<2i',r,ob+4); bc=struct.unpack_from('<H',r,ob+14)[0]
            if rop==0xcc0020: raw[h[3],77,bc].append((ci,w,hh))
        elif ty==123:
            et,op,lp=r[8],*struct.unpack_from('<2I',r,24)
            H,W=struct.unpack_from('<2I',r,op+60); ci=struct.unpack_from('<I',r,32+(76 if 0 else (60 if et==81 else 96)))[0]
            bpp=24 if ((W*24+31)//32*4)*H==ci else 32
            cmpd[h[3],et,bpp].append((ci,W,H))
for n,d in(('raw',raw),('cmp',cmpd)):
    for k in sorted(d): v=d[k]; print(n,k,len(v),'cb',min(v)[0],max(v)[0],'w',min(x[1] for x in v),max(x[1] for x in v),'h',min(x[2] for x in v),max(x[2] for x in v), 'max by cb',max(v))
