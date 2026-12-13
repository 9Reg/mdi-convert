import sys,io,contextlib,struct,subprocess,os,re,glob
S,P=sys.argv[1:3]; sys.path.insert(0,P+'/blc-34718'); sys.dont_write_bytecode=True
import bpgr_dec
src=open(S+'/cfb.py').read().split('mx={}')[0]
with contextlib.redirect_stdout(io.StringIO()): exec(src)
mx={}
for f in F:
    m=open(f,'rb').read()
    pg=list(bpgr_dec.pages(m)) if b'BLCT' in m else []
    if not pg: continue
    st=C(); o=struct.unpack_from('<I',m,4)[0]; k=struct.unpack_from('<H',m,o)[0]
    for i in range(k):
        t,ty,cn,v=struct.unpack_from('<HHII',m,o+2+12*i)
        if t==37680:
            for x in look(m[v:v+cn],st,0)[0]:
                if x[4][:6]==b'\x96\0DICT':
                    b=x[4][36:]; h,w=struct.unpack_from('<II',b,8); raw=bytes(24)+b
                    open(S+'/t.raw','wb').write(struct.pack('<III',w,h,len(raw))+raw+bytes(w*h))
                    subprocess.run([S+'/blc',S+'/t.raw','VERB=3'],env=dict(os.environ,DUMP=S+'/t.im'),capture_output=True)
                    im=open(S+'/t.im','rb').read(); L=[c for c in range(w) if im[(h-1)*w+c]]; p=-1; z=nb=0
                    for c in L: z+=c-p-1==0; nb+=not any(im[y*w+d] for y in range(h-1) for d in range(p+1,c)); p=c
                    print('DICT',w,h,'markers',len(L),'after last',w-1-L[-1],'zero width',z,'no black',nb,'marker col not blank',sum(any(im[y*w+c] for y in range(h-1)) for c in L))
                    print('id equal',[x[4][8:24]==m[a+24+20:a+24+36] for a,_ in pg])
    for o,l in pg:
        s=m[o+24:o+l]; x,y,bits,SS=bpgr_dec.posi(s[s.find(b'POSI'):])
        # pads: re-decode with pad tracking
        for B,n,d in SS:
            sb=[(c>>(7-i))&1 for c in d for i in range(8)]; pos=0; v=[0]*n; pn=0
            for b in range(B-1,-1,-1):
                sig=[i for i in range(n) if v[i]]; idx=[i for i in range(n) if not v[i]]
                pos+=len(sig)
                kp=8;i=0
                while i<len(idx):
                    k=kp//4
                    bit=sb[pos]; pos+=1
                    if not bit: i+=1<<k; kp+=3 if k else 2
                    else:
                        pos+=1; r=0
                        for _ in range(k): r=2*r+sb[pos]; pos+=1
                        i+=r; v[idx[i]]=1; i+=1; kp=max(kp-(5 if k else 0),0)
                for i in sig: v[i]=2*v[i] or 1
                e=(pos+7)//8*8; pn+=sum(sb[pos:e]); pos=e
            st[('BPGR ends',pos==len(sb),'pad ones',pn)]+=1; st['kmax']=max(st['kmax'],0)
    print({k:v for k,v in st.items() if 'BPGR' in str(k)})
