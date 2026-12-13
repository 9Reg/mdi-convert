"""BLCT step 6: shapes, pointers and the placed components. Needs ./blc (blc.c), ./dictstream (dict_cfb.py), n0..n2.tif (key pages 0-2 as 8-bit uncompressed TIFF, macOS tiffutil -extract, -none).
usage: python3 -I blct_prep.py <file.mdi> (writes pre2.pkl, t-*.raw/.im into the current folder; numbers only on stdout)"""
import sys,struct,zlib,pickle,subprocess,os,re,collections
S='./'
def blcimg(b,name):
    h,w=struct.unpack_from('<II',b,8); raw=bytes(24)+b
    open(name+'.raw','wb').write(struct.pack('<III',w,h,len(raw))+raw+bytes(w*h))
    x=subprocess.run(['./blc',name+'.raw','VERB=3'],env=dict(os.environ,DUMP=name+'.im'),capture_output=True,text=True).stdout.splitlines()[-1]
    return w,h,open(name+'.im','rb').read(),re.search(r'end (\d+) of (\d+)',x).groups()
def shapes(w,h,im):
    L=[x for x in range(w) if im[(h-1)*w+x]]; return L

D=open(sys.argv[1],'rb').read()
def tif(f):
    t=open(f,'rb').read(); e='>' if t[:2]==b'MM' else '<'; o=struct.unpack_from(e+'I',t,4)[0]; n=struct.unpack_from(e+'H',t,o)[0]; T={}
    for i in range(n):
        g,ty,c=struct.unpack_from(e+'HHI',t,o+2+12*i); fm,sz={1:('B',1),3:('H',2),4:('I',4)}.get(ty,(None,0))
        if not fm: continue
        a=o+10+12*i if sz*c<=4 else struct.unpack_from(e+'I',t,o+10+12*i)[0]
        T[g]=struct.unpack_from(e+str(c)+fm,t,a)
    W,H=T[256][0],T[257][0]; d=b''.join(t[a:a+c] for a,c in zip(T[273],T[279]))
    print(W,H,T[258],T[259],T.get(262),T.get(277),len(d))
    return W,H,T,d
out={}
for pg,(o,l) in enumerate(((8,21986),(28464,99668),(146806,96213))):
    W,H,T,d=tif(f'n{pg}.tif'); spp=T.get(277,(1,))[0]
    if T[258][0]==8:
        px=d[::spp]; key=bytes(1 if v<128 else 0 for v in px) if T[262][0]!=0 else bytes(1 if v>=128 else 0 for v in px)
    else: raise SystemExit('bits')
    s=D[o+24:o+l]; n=struct.unpack_from('<I',s,44)[0]; off=[struct.unpack_from('<I',s,48+4*i)[0] for i in range(n)]+[len(s)]
    S={s[off[i]:off[i]+4].decode():s[off[i]:off[i+1]] for i in range(n)}
    w,h,resi,e1=blcimg(S['RESI'][8:],'./t-resi'); w2,h2,at,e2=blcimg(S['PAGE'][9:],'./t-page')
    b=S['BITV']; N=struct.unpack_from('<I',b,8)[0]; bits=[(b[12+i//8]>>(7-i%8))&1 for i in range(N)]
    P=S['PTRS']; q=17 if P[12] else 13; Z=[]
    while q<len(P):
        a,c=struct.unpack_from('<II',P,q); z=zlib.decompress(P[q+8:q+8+c]); q+=8+c; v=[];i=0
        while i<len(z):
            if z[i]<255: v.append(z[i]); i+=1
            else: v.append(255+z[i+1]*256+z[i+2]); i+=3
        Z.append(v)
    print(pg,w,h,w2,h2,e1,e2,'key',sum(key),'resi',sum(resi),'resi not key',sum(1 for a,b in zip(resi,key) if a and not b),[len(z) for z in Z])
    def sh(w,h,im):
        L=[-1]+shapes(w,h,im); R=[]
        for a,b in zip(L,L[1:]):
            rows=[int.from_bytes(im[y*w+a+1:y*w+b],'big') for y in range(h-1)]
            g=[bytes(im[y*w+a+1:y*w+b]) for y in range(h-1)]
            while g and not any(g[-1]): g.pop()
            R.append((b-a-1,len(g),g))
        return R
    out[pg]=dict(W=W,H=H,key=key,resi=resi,shapes=sh(w2,h2,at),bits=bits,Z=Z)
d=open('dictstream','rb').read(); w,h,im,e=blcimg(d[36:],'./t-dict'); out['dict']=sh(w,h,im)

O=out
def comps(T,W,H):
    par=[];runs=[]
    def find(a):
        while par[a]!=a: par[a]=par[par[a]]; a=par[a]
        return a
    prev=[]
    for y in range(H):
        row=T[y*W:(y+1)*W]; cur=[]; x=row.find(1)
        while x>=0:
            e=row.find(0,x); e=W if e<0 else e
            i=len(par); par.append(i); runs.append((y,x,e)); cur.append(i); x=row.find(1,e)
        j=0
        for i in cur:
            _,a,b=runs[i]
            while j<len(prev) and runs[prev[j]][2]<a: j+=1
            k=j
            while k<len(prev) and runs[prev[k]][1]<=b:
                par[find(i)]=find(prev[k]); k+=1
        prev=cur
    G=collections.defaultdict(list)
    for i,r in enumerate(runs): G[find(i)].append(r)
    return list(G.values())
if 1:
    for pg in (0,1,2):
        q=O[pg]; T=bytes(a&~b&1 for a,b in zip(q['key'],q['resi'])); C=comps(T,q['W'],q['H'])
        box=[]
        for c in C:
            y0=min(r[0] for r in c);y1=max(r[0] for r in c);x0=min(r[1] for r in c);x1=max(r[2] for r in c)
            box.append((y0,x0,y1-y0+1,x1-x0,sum(r[2]-r[1] for r in c)))
        box.sort(); q['box']=box; print(pg,len(box),'big',sum(b[4]>8 for b in box),'marks',len(q['bits']),'top blank',sum(not any(s[2][0]) for s in q['shapes']),sum(not any(s[2][0]) for s in O['dict']))
        # sequence
        z=list(q['Z'][0]); own=iter(q['Z'][1]) if len(q['Z'])>1 else iter(range(10**6))
        seq=[];zi=iter(z)
        for b in q['bits']: seq.append(('p',next(own)) if b else ('d',next(zi)))
        q['seq']=seq
        hh=collections.Counter((b[3],b[2]) for b in box); 
        n=0
        for t,i in seq:
            w,h,g=(q['shapes'] if t=='p' else O['dict'])[i]; n+=(w,h) in hh
        print('  marks with a component of their size',n)
    pickle.dump(O,open('pre2.pkl','wb'))
