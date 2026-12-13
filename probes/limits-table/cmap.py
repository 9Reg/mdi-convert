import struct,re,sys,glob,unicodedata
def tabs(b,base=0):
    n=struct.unpack_from('>H',b,base+4)[0]
    return {b[base+12+16*i:base+16+16*i]:struct.unpack_from('>2I',b,base+20+16*i) for i in range(n)}
def subs(b,base=0):
    o,l=tabs(b,base)[b'cmap']; n=struct.unpack_from('>H',b,o+2)[0]; r=[]
    for i in range(n):
        p,e,x=struct.unpack_from('>HHI',b,o+4+8*i); r.append((p,e,struct.unpack_from('>H',b,o+x)[0],o+x))
    return r
def cmap(b,o):
    f=struct.unpack_from('>H',b,o)[0]; m={}
    if f==0: m={c:b[o+6+c] for c in range(256) if b[o+6+c]}
    elif f==6:
        s,n=struct.unpack_from('>2H',b,o+6); m={s+i:struct.unpack_from('>H',b,o+10+2*i)[0] for i in range(n)}
    elif f==4:
        n=struct.unpack_from('>H',b,o+6)[0]//2; en=struct.unpack_from('>%dH'%n,b,o+14); st=struct.unpack_from('>%dH'%n,b,o+16+2*n); de=struct.unpack_from('>%dH'%n,b,o+16+4*n); ro=struct.unpack_from('>%dH'%n,b,o+16+6*n)
        for i in range(n):
            for c in range(st[i],min(en[i],65534)+1):
                if ro[i]==0: g=(c+de[i])&65535
                else:
                    g=struct.unpack_from('>H',b,o+16+6*n+2*i+ro[i]+2*(c-st[i]))[0]; g=(g+de[i])&65535 if g else 0
                if g: m[c]=g
    elif f==12:
        n=struct.unpack_from('>I',b,o+12)[0]
        for i in range(n):
            a,z,g=struct.unpack_from('>3I',b,o+16+12*i)
            for c in range(a,z+1): m[c]=g+c-a
    return m
