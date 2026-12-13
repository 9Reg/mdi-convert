"""BLCT: the document's shape table. Finds the compound file in tag 37680 and saves the stream holding 96 00 DICT.
usage: dict_cfb.py <out> <file.mdi>"""
import struct,sys
d=open(sys.argv[2],'rb').read()
i=d.find(bytes.fromhex('d0cf11e0a1b11ae1')); c=d[i:i+9728]; print('cfb at',i,'len',len(c))
ss=1<<struct.unpack_from('<H',c,30)[0]; ms=1<<struct.unpack_from('<H',c,32)[0]
nf,dirs=struct.unpack_from('<II',c,44); mini_cut,mfat0,nmf=struct.unpack_from('<III',c,56)
dif=[x for x in struct.unpack_from('<109I',c,76) if x<0xfffffffa]
sec=lambda n:c[512+n*ss:512+(n+1)*ss]
fat=[y for x in dif for y in struct.unpack(f'<{ss//4}I',sec(x).ljust(ss,b'\0'))]
def chain(s):
    o=b''
    while s<0xfffffffa: o+=sec(s); s=fat[s]
    return o
D=chain(dirs); E=[D[j:j+128] for j in range(0,len(D),128)]
root=None; mf=b''
if nmf: mf=chain(mfat0)
mfat=struct.unpack(f'<{len(mf)//4}I',mf)
for k,e in enumerate(E):
    nl=struct.unpack_from('<H',e,64)[0]
    if not nl: continue
    nm=e[:nl-2].decode('utf-16le'); st,sz=struct.unpack_from('<II',e,116); ty=e[66]
    if ty==5: root=chain(st)
    if ty==2:
        if sz<mini_cut:
            o=b''; s=st
            while s<0xfffffffa: o+=root[s*ms:(s+1)*ms]; s=mfat[s]
        else: o=chain(st)
        o=o[:sz]; j=o.find(b'DICT'); print(k,repr(nm) if j>=0 else len(nm),ty,sz,'DICT at',j, 'len',len(o))
        if j>=0: open(sys.argv[1],'wb').write(o)
