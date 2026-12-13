import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages,struct,zlib
from collections import Counter
C=Counter(); Px={}
def k(*a):
    C[a]+=1; Px.setdefault(a,set()).add((fi,pi))
for fi,pi,t,h,z in pages.load(sys.argv[1]):
    e=zlib.decompress(z);p=0
    b=struct.unpack_from('<4i',e,8); fr=struct.unpack_from('<4i',e,24); dv=struct.unpack_from('<4i',e,72); mi=struct.unpack_from('<2i',e,100)
    W,H=t[256][0],t[257][0]; rx=t[282][0]/t[282][1]; ry=t[283][0]/t[283][1]
    k('f4',h[3],'f5',h[4],'TIFF',W,H,rx,ry,'dev',dv,'frame',fr,'micro',mi)
    k('bounds inside dev',b[0]>=0 and b[1]>=0 and b[2]<=dv[0] and b[3]<=dv[1])
    k('274',t.get(274),'296',t.get(296),'258',t.get(258),'262',t.get(262),'277',t.get(277),'278==H',t.get(278)==(H,))
for a,n in sorted(C.items(),key=str): print(n,len({x[0] for x in Px[a]}),*a)
