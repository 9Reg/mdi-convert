"""BPGR (step 7): decodes the four streams of every page's POSI and judges them by the end of the data; with -c every rule is moved once (controls).
usage: python3 -I bpgr_dec.py <file.mdi> [-c]   numbers only"""
import struct,sys
DEF=dict(L=4,Up=3,Dn=5,Uq=2,D0=0,km=99,sign='before',k0=2,reset=1,order='ref,x1',pad='after x1',floor=0)
def pages(m):
    """(strip offset, length) of the BLCT pages, from the IFD chain (little endian)"""
    o=struct.unpack_from('<I',m,4)[0]
    while o:
        n=struct.unpack_from('<H',m,o)[0]; T={}
        for i in range(n):
            t,ty,c,v=struct.unpack_from('<HHII',m,o+2+12*i); T[t]=v if not(ty==3 and c==1) else v&0xffff
        if m[T[273]+26:T[273]+30]==b'BLCT': yield T[273],T[279]
        o=struct.unpack_from('<I',m,o+2+12*n)[0]
def posi(s):
    """POSI section (from its four letters): x, y, line bits, [(B, n, data)] * 4"""
    x,y,n,l,nb=struct.unpack_from('<HHIII',s,8); q=24; bits=[(s[q+i//8]>>(7-i%8))&1 for i in range(nb)]; q+=(nb+7)//8; S=[]
    while len(S)<4:
        a,ver=struct.unpack_from('<HH',s,q); assert (a,ver,s[q+4:q+8])==(20,110,b'BPGR')
        two,B,c=struct.unpack_from('<III',s,q+8); e=s.find(b'\x14\0\x6e\0BPGR',q+20); e=len(s) if e<0 else e; assert two==2
        assert s[q+20]==B; S.append((B,c,s[q+21:e])); q=e
    assert q==len(s) and sum(bits)==l; return x,y,bits,S
def decode(B,n,d,**o):
    """values; used bits, all bits. raises ValueError (a run past the plane, or the data is short)"""
    P=dict(DEF,**o); L,Up,Dn,Uq,D0=P['L'],P['Up'],P['Dn'],P['Uq'],P['D0']; sb=[(c>>(7-i))&1 for c in d for i in range(8)]; pos=0; v=[0]*n; sg=[0]*n; kp=P['k0']*L
    def take(k):
        nonlocal pos
        if pos+k>len(sb): raise ValueError('short')
        r=0
        for _ in range(k): r=2*r+sb[pos]; pos+=1
        return r
    for b in range(B-1,-1,-1):
        sig=[i for i in range(n) if v[i]]; idx=[i for i in range(n) if not v[i]]
        def ref():
            for i in sig: v[i]=2*v[i]+take(1)
        def x1():
            nonlocal kp
            if P['reset']: kp=P['k0']*L
            i=0
            while i<len(idx):
                k=kp//L
                if not take(1): i+=1<<k; kp=min(kp+(Up if k else Uq),P['km']*L)
                else:
                    s=take(1) if P['sign']=='before' else 0
                    i+=take(k)
                    if P['sign']=='after': s=take(1)
                    if i>=len(idx): raise ValueError('run')
                    v[idx[i]]=1; sg[idx[i]]=s; i+=1; kp=max(kp-(Dn if k else D0),P['floor'])
        def pad():
            nonlocal pos
            pos=(pos+7)//8*8
        for f in ((ref,x1) if P['order']=='ref,x1' else (x1,ref)):
            f()
            if P['pad']=='both' or P['pad']=='after '+f.__name__: pad()
    if P['pad']=='none': pad()
    return [-a if s else a for a,s in zip(v,sg)],pos,len(sb)
def score(ST,**o):
    ok=0
    for B,n,d in ST:
        try: r=decode(B,n,d,**o); ok+=r[1]==r[2]
        except ValueError: pass
    return ok
if __name__=='__main__':
    m=open(sys.argv[1],'rb').read(); ST=[]
    for o,l in pages(m):
        s=m[o+24:o+l]; x,y,bits,S=posi(s[s.find(b'POSI'):]); ST+=S
        for B,n,d in S:
            v,u,t=decode(B,n,d); print('B',B,'n',n,'bytes',len(d),'used bits',u,'of',t,'min',min(v),'max',max(v))
    if '-c' in sys.argv:
        print('as settled',score(ST))
        for k,vs in (('L',(3,5,8)),('Up',(2,4)),('Dn',(3,4,6)),('Uq',(0,1,3)),('D0',(1,5)),('km',(4,5,6,7,8,9,10)),('k0',(1,3)),('floor',(-1,-2,1)),('reset',(0,)),('sign',('after','none')),('order',('x1,ref',)),('pad',('both','after ref','none'))):
            print(k,[(x,score(ST,**{k:x})) for x in vs])
        print('S13 as printed (Up 4)',score(ST,Up=4),'and no reset, no pads, sign after',score(ST,Up=4,reset=0,pad='none',sign='after',order='x1,ref'))
        import random; random.seed(1); t=0
        for B,n,d in ST*20:
            r=bytes(random.randrange(256) for _ in d)
            try: q=decode(B,n,r); t+=q[1]==q[2]
            except ValueError: pass
        print('random data of the same lengths, ends exactly',t,'of',20*len(ST))
