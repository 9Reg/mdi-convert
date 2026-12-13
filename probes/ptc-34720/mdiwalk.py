"""Hostile-safe MDI (EP*\0 TIFF) walker: yields per-page dict with tags and strip bounds."""
import struct, os
MAXIFD=10000; MAXTAGS=500
def pages(path):
    sz=os.path.getsize(path)
    with open(path,'rb') as f: d=f.read()
    if len(d)<8 or d[:4] not in (b'EP*\0', b'II*\0'): raise ValueError('magic')
    off=struct.unpack_from('<I',d,4)[0]; seen=set(); n=0
    while off and n<MAXIFD:
        if off in seen or off+2>len(d): break
        seen.add(off); n+=1
        cnt=struct.unpack_from('<H',d,off)[0]
        if cnt>MAXTAGS or off+2+12*cnt+4>len(d): break
        tags={}
        for i in range(cnt):
            t,ty,c,v=struct.unpack_from('<HHII',d,off+2+12*i)
            sz_={1:1,2:1,3:2,4:4,5:8,7:1}.get(ty,1)*c
            if sz_<=4: raw=d[off+2+12*i+8:off+2+12*i+8+sz_]
            else:
                if v+sz_>len(d) or sz_>1<<20: raw=b''
                else: raw=d[v:v+sz_]
            if ty==3: val=list(struct.unpack('<%dH'%c,raw)) if len(raw)==2*c else None
            elif ty==4: val=list(struct.unpack('<%dI'%c,raw)) if len(raw)==4*c else None
            elif ty==2: val=raw.rstrip(b'\0').decode('latin1')
            elif ty==5: val=list(struct.unpack('<%dI'%(2*c),raw)) if len(raw)==8*c else None
            else: val=raw
            tags[t]=val
        so=tags.get(273); sc=tags.get(279)
        strips=[]
        if so and sc:
            for o,l in zip(so,sc):
                if o+l<=len(d): strips.append((o,l))
        yield dict(index=n-1,tags=tags,strips=strips,data=d)
        off=struct.unpack_from('<I',d,off+2+12*cnt)[0]
