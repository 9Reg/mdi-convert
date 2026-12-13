"""the twelve BPGR streams as a C header for bpgr.c. usage: python3 -I bpgr_streams.py <file.mdi> > streams.h"""
import struct,itertools,sys
m=open(sys.argv[1],'rb').read()
ST=[]
for o,l in ((8,21986),(28464,99668),(146806,96213)):
    s=m[o+24:o+l]; p=s.find(b'POSI'); s=s[p:]; L=[j for j in range(len(s)) if s[j:j+4]==b'BPGR']
    for j,e in zip(L,L[1:]+[len(s)+4]):
        B,n=struct.unpack_from('<II',s,j+8); d=s[j+16:e-4]; assert d[0]==B; ST.append((B,n,d[1:]))
print('static int SB[12]={%s},SN[12]={%s},SL[12]={%s};'%tuple(','.join(str(x) for x in t) for t in ([s[0] for s in ST],[s[1] for s in ST],[len(s[2]) for s in ST])))
for i,(b,n,d) in enumerate(ST): print('static unsigned char S%d[]={%s};'%(i,','.join(map(str,d))))
print('static unsigned char*SD[12]={%s};'%','.join(f'S{i}' for i in range(12)))
