import struct,glob,collections,sys,io,contextlib
with contextlib.redirect_stdout(io.StringIO()): exec(open(sys.argv[1]).read().split('mx={}')[0])
mx={}; st=C(); names=C(); dd=C(); par=C()
for f in F:
    m=open(f,'rb').read(); o=struct.unpack_from('<I',m,4)[0]; k=struct.unpack_from('<H',m,o)[0]
    for i in range(k):
        t,ty,cn,v=struct.unpack_from('<HHII',m,o+2+12*i)
        if t!=37680: continue
        info,E=look(m[v:v+cn],st,0)
        # tree paths
        def nm(e): return e[:struct.unpack_from('<H',e,64)[0]-2].decode('utf-16le')
        P={}
        def walk(i,pre):
            if i==0xffffffff: return
            e=E[i]; l,r,ch=struct.unpack_from('<III',e,68); walk(l,pre); walk(r,pre); P[i]=pre+[nm(e)]
            if e[66]==1: walk(ch,pre+[nm(e)])
        walk(struct.unpack_from('<I',E[0],76)[0],[])
        for j,p in P.items(): names['/'.join(ascii(x) for x in p)]+=1
        for x in info:
            b=x[4]
            if b[:6]==b'\x96\0DICT':
                dd[('len',len(b))]+=1; dd['path '+'/'.join(P[x[0]])]+=1
                dd[('u16 6',struct.unpack_from('<H',b,6)[0])]+=1
                dd['id zero']+=b[8:24]==bytes(16)
                if len(b)>=36: dd[('24,28,32,34',struct.unpack_from('<I',b,24)[0],struct.unpack_from('<I',b,28)[0]==len(b)-32,struct.unpack_from('<HH',b,32))]+=1
                if len(b)>=52: dd[('img hdr',b[36:42]==b'\x96\0BLCR',struct.unpack_from('<II',b,44) if len(b)>=52 else 0)]+=1
for k,v in names.items():
    if v>=57: print(k,v)
print(sum(1 for k,v in names.items() if v<57),'names seen in fewer files')
for k in sorted(dd,key=str): print(k,dd[k])
