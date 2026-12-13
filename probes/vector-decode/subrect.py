import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages,struct,zlib
for fi,pi,t,h,z in pages.load(sys.argv[1]):
    e=zlib.decompress(z);p=0
    while p<len(e):
        ty,sz=struct.unpack_from('<II',e,p); r=e[p:p+sz]; p+=sz
        if ty!=123 or r[8]!=81: continue
        xd,yd,xs,ys,cx,cy=struct.unpack_from('<6i',r,32+24); dw,dh=struct.unpack_from('<2i',r,32+72); H,W=struct.unpack_from('<2I',r,112+60)
        if (cx,cy)!=(W,H): print(fi,pi,'src',xs,ys,cx,cy,'pic',W,H,'dst',xd,yd,dw,dh)
