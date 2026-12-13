"""Tag 37686 -> list of (ink XML node, ISF bytes). OLE2 compound file (MS-CFB) read with caps; numbers only are printed elsewhere."""
import struct,zlib,re,base64
def cfb(b):
    if b[:8]!=bytes.fromhex('d0cf11e0a1b11ae1'): raise ValueError('cfb magic')
    ss=1<<struct.unpack_from('<H',b,30)[0]; ms=1<<struct.unpack_from('<H',b,32)[0]
    if ss not in(512,4096) or ms!=64: raise ValueError('cfb sector')
    nfat,dirs=struct.unpack_from('<I',b,44)[0],struct.unpack_from('<I',b,48)[0]
    cut=struct.unpack_from('<I',b,56)[0]; mf=struct.unpack_from('<I',b,60)[0]
    sec=lambda i:b[(i+1)*ss:(i+2)*ss]
    fat=[]
    for i in struct.unpack_from('<109I',b,76)[:min(nfat,109)]:
        s=sec(i); fat+=struct.unpack('<%dI'%(len(s)//4),s)
    def chain(i,t,get):
        o=[];n=0
        while i<len(t) and n<=len(t): o.append(get(i)); i=t[i]; n+=1
        return b''.join(o)
    D=chain(dirs,fat,sec); mfat=chain(mf,fat,sec); mfat=struct.unpack('<%dI'%(len(mfat)//4),mfat)
    ents=[D[i:i+128] for i in range(0,len(D)-127,128)]; out={}; mini=b''
    for e in ents:
        t=e[66]; nm=e[:max(0,struct.unpack_from('<H',e,64)[0]-2)].decode('utf-16le','replace')
        st,sz=struct.unpack_from('<IQ',e,116); sz=min(sz,len(b))
        if t==5: mini=chain(st,fat,sec)[:sz]
        elif t==2: out[nm]=(chain(st,mfat,lambda i:mini[i*64:i*64+64]) if sz<cut else chain(st,fat,sec))[:sz]
    return out
def blob(raw):
    """raw 37686 value -> (header fields, InkStream bytes, all stream names)"""
    h=struct.unpack_from('<5I',raw,0); o=zlib.decompressobj(); x=o.decompress(raw[20:],1<<24)
    S=cfb(x); return h,len(x),S
def nodes(stream):
    """InkStream -> (24 byte prefix, xml text, tail)"""
    n=struct.unpack_from('<I',stream,24)[0]; return stream[:24],stream[28:28+n],stream[28+n:]
def strokes(xml):
    out=[]
    for h in re.findall(rb'<HostedNode>(.*?)</HostedNode>',xml,re.S):
        r=re.search(rb'<BoundingRect X="(-?\d+)" Y="(-?\d+)" Width="(\d+)" Height="(\d+)"',h)
        for m in re.findall(rb'<InkStroke>base64:([^<]*)</InkStroke>',h): out.append((tuple(map(int,r.groups())) if r else None,base64.b64decode(m)))
    return out
