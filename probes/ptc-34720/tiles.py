import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
def strip34720(p,idx):
    for pg in pages(p):
        if pg['index']==idx:
            o,l=pg['strips'][0]; return pg['data'][o:o+l]
def bands(d):
    l=len(d); offs=[]; i=86; prev=-1
    while i+4<=l:
        v=struct.unpack_from('<I',d,i)[0]
        if v<prev or v>l: break
        offs.append(v); prev=v; i+=4
    base=86+4*len(offs); ends=offs[1:]+[l-base]
    return [d[base+s:base+e] for s,e in zip(offs,ends)]
def tiles(b):
    out=[]; i=0
    while i+2<=len(b) and len(out)<1000:
        n=struct.unpack_from('<H',b,i)[0]
        if n<6 or i+n>len(b): out.append(('BAD',i,n)); break
        out.append(b[i:i+n]); i+=n
    return out
if __name__=='__main__':
    d=strip34720(sys.argv[1],int(sys.argv[2])); B=bands(d)
    H,W=struct.unpack_from('<II',d,60)
    cnt={}
    for k,b in enumerate(B):
        t=tiles(b); bad=[x for x in t if isinstance(x,tuple)]
        cnt[len(t)]=cnt.get(len(t),0)+1
        if bad: print('band',k,'bad',bad)
    print('H',H,'W',W,'bands',len(B),'tiles-per-band histogram',cnt)
    for k in [int(x) for x in sys.argv[3].split(',')]:
        for j,t in enumerate(tiles(B[k])[:int(sys.argv[4])]):
            print('b%d t%d len %d u16 %s'%(k,j,len(t),struct.unpack_from('<3H',t)), t[6:].hex() if len(t)<80 else t[6:40].hex()+'...'+t[-24:].hex())
