import struct,sys,glob,os
from collections import defaultdict
Up=[3,3,4,5,6,8]; Dn=[0,3,6,6,8,10,12]
def run(name,QM=7,T=4,cut=True):
    raw=open(name,'rb').read(); W,H,l=struct.unpack('<III',raw[:12]); d=raw[12:12+l]; key=raw[12+l:]
    st=40
    while d[st]==0xa0: st+=1
    B=(st-40); 
    bits=''.join(f'{x:08b}' for x in d[st:st+6000]); 
    if bits[:2]!='01': return None
    uni=[int(c) for c in bits[2:62]][::-1]; pos=122
    key=key[B*60*W:]
    P=[[0]*(W+4) for _ in range(2)]+[[0,0]+list(key[y*W:y*W+W])+[0,0] for y in range(60)]
    kp={}; left={}; need={}; n=0; F={}; used=defaultdict(int)
    for y in range(60):
        if uni[y]: continue
        a,b,r=P[y],P[y+1],P[y+2]
        for x in range(W):
            c=a[x+1]<<9|a[x+2]<<8|a[x+3]<<7|b[x]<<6|b[x+1]<<5|b[x+2]<<4|b[x+3]<<3|b[x+4]<<2|r[x]<<1|r[x+1]
            v=r[x+2]
            if not left.get(c):
                k=kp.get(c,16)>>4
                if bits[pos]=='0': left[c]=1<<k; need[c]=-1; kp[c]=kp.get(c,16)+Up[min(k,5)]; pos+=1
                else:
                    e=int(bits[pos+1:pos+1+k] or '0',2); left[c]=e+1; need[c]=1; kp[c]=max(0,kp.get(c,16)-Dn[min(k,6)]); pos+=1+k
                n+=1
            left[c]-=1
            err= need[c]==1 and left[c]==0
            p=v^err
            S=F.get(c) or {q:q for q in range(8)}
            N={}
            for q0,q in S.items():
                if (0 if q>=T else 1)==p: N[q0]=min(QM,q+1) if v==0 else max(0,q-1)
            if not N:
                return name,B,n,(y,x),f'{c:010b}',F,v,p
            F[c]=N
    e=(pos+7)//8; return name,B,n,'OK',d[st+e:st+e+4].hex(),F,0,0
if __name__=='__main__':
    tot=defaultdict(lambda:set(range(8)))
    for f in sorted(glob.glob('out/*.raw')):
        r=run(f)
        if r is None: continue
        print(os.path.basename(r[0]),r[1:5],'v%dp%d'%r[6:8])
        for c,N in r[5].items(): tot[c]&=set(N)
    tab=defaultdict(list)
    from collections import Counter
    for c,F in tot.items():
        if F!=set(range(4,8)) and F!=set(range(4)): tab[bin(c).count('1')].append((f'{c:010b}',sorted(F)))
        if not F: print('empty',f'{c:010b}')
    for p in sorted(tab): print(p,Counter(str(f) for _,f in tab[p]).most_common(12))
    import pickle; pickle.dump({c:sorted(F) for c,F in tot.items()},open('out/feas.pkl','wb')); print(len(tot))
