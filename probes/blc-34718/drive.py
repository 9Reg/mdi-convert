import struct,sys
name,maxw=sys.argv[1],int(sys.argv[2])
raw=open('out/%s.raw'%name,'rb').read(); W,H,l=struct.unpack('<III',raw[:12]); d=raw[12:12+l]; key=raw[12+l:]
bits=''.join(f'{x:08b}' for x in d[40:40+4000]); pos=2
rows=min(60,H)
assert bits[:2]=='01'
uni=[int(c) for c in bits[2:62]][::-1]; pos=122
def px(y,x): return 0 if y<0 or x<0 or x>=W else key[y*W+x]
def ctx(y,x):
    c=0
    for t in(-1,0,1): c=c<<1|px(y-2,x+t)
    for t in(-2,-1,0,1,2): c=c<<1|px(y-1,x+t)
    for t in(-2,-1): c=c<<1|px(y,x+t)
    return c
seq={}; vis=[]
for y in range(rows):
    if uni[y]: continue
    for x in range(W):
        c=ctx(y,x); seq.setdefault(c,[]).append(key[y*W+x]); vis.append((y,x,c))
Up=[3,3,4,5,6,8]; Dn=[0,3,6,6,8,10,12]
kp={}; left={}; idx={}; nw=0
for y,x,c in vis:
    i=idx.get(c,0); idx[c]=i+1
    if left.get(c,0)>0: left[c]-=1; continue
    k=kp.get(c,16)>>4; s=seq[c][i:]
    if bits[pos]=='0': w='0'; n=1<<k; kp[c]=kp.get(c,16)+Up[min(k,5)]; pos+=1; tok='R%d'%n
    else:
        r=int(bits[pos+1:pos+1+k] or '0',2); w=bits[pos:pos+1+k]; n=r+1; kp[c]=max(0,kp.get(c,16)-Dn[min(k,6)]); pos+=1+k; tok='E%d'%r
    left[c]=n-1; nw+=1
    b=f'{c:010b}'; u=s[:n]
    print('%d (%d,%d) %s.%s.%s k%d %s hist %s | next %s%s'%(nw,y,x,b[:3],b[3:8],b[8:],k,tok,''.join(map(str,seq[c][max(0,i-12):i])),''.join(map(str,u[:24])),'' if len(u)<=24 else '..%d ones'%sum(u)))
    if nw>=maxw: break
print('----')
