import sys,struct,glob,collections,zlib,re,base64,math
sys.path.insert(0,sys.argv[1]+'/marks'); sys.dont_write_bytecode=True
from ink import *; import isf,packet
import os; R=os.environ['MEDIA']; C=collections.Counter; st=C(); ratios=[]; mxn=mxp=mxs=0; mxpt=0.; frng=[1e9,0]; hdrs=C(); mxin=mxx=0; tags=C(); rtf=C(); mats=C(); pk=[0,0]; tm=0; jp=[]; maxlen=0; ratio2=[]
for f in sorted(glob.glob(R+'/*.mdi')):
    m=open(f,'rb').read(); o=struct.unpack_from('<I',m,4)[0]
    while o:
        k=struct.unpack_from('<H',m,o)[0]; T={}; raw=None
        for i in range(k):
            t,ty,c,v=struct.unpack_from('<HHII',m,o+2+12*i); T[t]=v if ty!=3 or c>2 else v&0xffff
            if t==37686: raw=m[v:v+c]
        if raw:
            W,H=T[256],T[257]; dpi=struct.unpack_from('<I',m,T[282])[0]; st['pages']+=1
            h,n,SS=blob(raw); mxin=max(mxin,n); p,x,tl=nodes(SS['InkStream']); mxx=max(mxx,len(x)); st[('inflated',n>64*1024)]+=0
            N=0; area=0; pts=0
            for nd in re.findall(rb'<HostedNode>(.*?)</HostedNode>',x,re.S):
                N+=1
                st['ScalarTransform']+= b'<ScalarTransform' in nd
                for mm in re.findall(rb'Mat(\d)="([^"]*)"',nd):
                    mats['Mat'+mm[0].decode()+(' int' if re.fullmatch(rb'-?\d+',mm[1]) else ' dec' if re.fullmatch(rb'-?\d+\.\d+',mm[1]) else ' other')]+=1
                    v=float(mm[1]); mats['rng '+mm[0].decode()]=max(mats['rng '+mm[0].decode()],abs(v))
                g=re.search(rb'<BoundingRect X="(-?\d+)" Y="(-?\d+)" Width="(\d+)" Height="(\d+)"',nd); X,Y,BW,BH=map(int,g.groups()); st['box min']=min(st['box min'],X,Y); st['box max']=max(st['box max'],X+BW,Y+BH); st['zero box']+= BW==0 or BH==0
                hr=re.search(rb'<HostedBoundingRect X="(-?\d+)" Y="(-?\d+)" Width="(\d+)" Height="(\d+)"',nd); st['zero hosted box']+= int(hr[3])==0 or int(hr[4])==0
                if b'<Text>' in nd or b'<Image>' in nd:
                    area+=max(0,min(W,(X+BW)*dpi//1000)-max(0,X*dpi//1000))*max(0,min(H,(Y+BH)*dpi//1000)-max(0,Y*dpi//1000))
                for b in re.findall(rb'<InkStroke>base64:([^<]*)</InkStroke>',nd):
                    d=base64.b64decode(b); q=isf.parse(d); a=q['attrs'][0]; hl=a.get('rop')==9
                    for s in q['strokes']:
                        A=packet.points(s,len(q['desc'])); pts+=s['n']; mxs=max(mxs,s['n']); st['n=0']+=s['n']==0; st['n=1']+=s['n']==1
                        t=q['tr'][0]; 
                        for fl in t[:4]:
                            if fl: frng[0]=min(frng[0],abs(fl)); frng[1]=max(frng[1],abs(fl))
                        st['trans max']=max(st['trans max'],abs(t[4]),abs(t[5])); st['b,c exactly 0']+= t[1]==0 and t[2]==0
                        st['a<0 or d<0']+= t[0]<0 or t[3]<0
                        w=max(1,a['width']*dpi/2540); hh=max(1,a['height']*dpi/2540)
                        P=[((t[0]*u+t[4])*dpi/2540,(t[3]*v+t[5])*dpi/2540) for u,v in zip(A[0],A[1])]
                        mxpt=max([mxpt]+[max(abs(u),abs(v)) for u,v in P])
                        st['points off page']+=sum(not(0<=u<W and 0<=v<H) for u,v in P)
                        for u,v in zip(P,P[1:] or P):
                            bx=max(0,min(W,math.ceil(max(u[0],v[0])+w/2)+1)-max(0,math.floor(min(u[0],v[0])-w/2)))*max(0,min(H,math.ceil(max(u[1],v[1])+hh/2)+1)-max(0,math.floor(min(u[1],v[1])-hh/2)))
                            area+=bx*(1 if hl else 1)
                        st['before tr/attr']+=0
            ratios.append(area/(W*H)); mxn=max(mxn,N); mxp=max(mxp,pts); tm=max(tm,len(raw))
        o=struct.unpack_from('<I',m,o+2+12*k)[0]
print(dict(st)); print('max nodes/page',mxn,'max pts/page',mxp,'max pts/stroke',mxs,'max |point| px',mxpt,'|float| range',frng,'inflated max',mxin,'xml max',mxx,'raw max',tm)
print('work/page ratio: max %.3f, top5'%max(ratios),[round(r,3) for r in sorted(ratios)[-5:]]); print(dict(mats))
