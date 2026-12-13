import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
p=sys.argv[1]; want=int(sys.argv[2]); show=[int(x) for x in sys.argv[3].split(',')]
for pg in pages(p):
    if pg['index']!=want: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    H,W=struct.unpack_from('<II',d,60)
    offs=[]; i=86; prev=-1
    while i+4<=l:
        v=struct.unpack_from('<I',d,i)[0]
        if v<prev or v>l: break
        offs.append(v); prev=v; i+=4
    base=86+4*len(offs); ends=offs[1:]+[l-base]
    sizes=[e-s for s,e in zip(offs,ends)]
    print('H',H,'W',W,'n',len(offs),'sizes first 20',sizes[:20],'last 5',sizes[-5:])
    for k in show:
        if k<0: k+=len(offs)
        b=d[base+offs[k]:base+ends[k]]
        print('band',k,'size',len(b),'u16s',list(struct.unpack_from('<8H',b,0)) if len(b)>=16 else '', b[:48].hex(' '))
