"""A fill of some opacity against the key: box of the differing pixels, then candidate formulas, wrong samples in the box and control opacities.
usage: fill.py <page.rgb> <page.diff> (under.c) <W> <dpi> <X> <Y> <Width> <Height> (BoundingRect) <COLORREF> <opacity>; counts only"""
import sys,struct,collections
rgb=open(sys.argv[1],'rb').read(); d=open(sys.argv[2],'rb').read(); W,dpi,X,Y,w,h,col,op=map(int,sys.argv[3:])
L=list(struct.iter_unpack('<II6B',d)); D={q[1]*W+q[0]:q[5:] for q in L}; f=lambda v:(v*dpi*2+1000)//2000
box=(f(X),f(Y),f(X+w),f(Y+h)); seen=(min(q[0] for q in L),min(q[1] for q in L),max(q[0] for q in L)+1,max(q[1] for q in L)+1)
print('box of the differing px',seen,'of the node',box,'differing px',len(L),'box px',(box[2]-box[0])*(box[3]-box[1]),'outside',sum(not(box[0]<=q[0]<box[2] and box[1]<=q[1]<box[3]) for q in L))
m=[collections.Counter() for _ in range(3)]
for y in range(box[1],box[3]):
    for x in range(box[0],box[2]):
        i=y*W+x; p=rgb[3*i:3*i+3]; k=D.get(i,p)
        for c in range(3): m[c][p[c],k[c]]+=1
print('page values in the box by channel',[len({p for p,_ in v}) for v in m],'a function of the page value',[len(v)==len({p for p,_ in v}) for v in m])
C=[col>>8*c&255 for c in range(3)]; r=lambda a:(2*a+255)//510
for n,q in(('r(c a) + r(p (255 - a))',lambda c,p,a:r(c*a)+r(p*(255-a))),('r(c a + p (255 - a))',lambda c,p,a:r(c*a+p*(255-a))),('cut(c a + p (255 - a), 255)',lambda c,p,a:(c*a+p*(255-a))//255),('(c a + p (256 - a)) >> 8',lambda c,p,a:(c*a+p*(256-a))>>8)):
    print(n,'wrong samples at opacity',{a:sum(v for c in range(3) for (p,k),v in m[c].items() if q(C[c],p,a)!=k) for a in(op-1,op,op+1)})
