import sys; sys.path[:0]=['/s/pylib']
import numpy as np, os, pickle
sys.path.insert(0,'/w'); from mdiwalk import pages
L={'sample-mdi-34718-1':[0],'reference-34718-1':[1],'sample-mdi-34718+34720-1':[1],'sample-mdi-34718+34720-2':[1],'sample-mdi-34718+34720-4':[3,4,9,10],'sample-mdi-34718+34720-3':[1,2]+list(range(4,21))}
out=[]
for b in L:
  for p in pages('/m/%s.mdi'%b):
    i=p['index']
    if i not in L[b]: continue
    o,l=p['strips'][0]; d=p['data'][o:o+l]; W=p['tags'][256][0]; H=p['tags'][257][0]
    g=np.unpackbits(np.load('/s/out/%s-p%d.npy'%(b,i)),axis=1)[:,:W]
    pos=40; found=0; tot=0; log=[]; nb=-(-H//60)
    for k in range(nb):
        s=g[k*60:k*60+60]; n=len(s)
        u=(s.min(1)==s.max(1)); f=s[:,0]
        if u.all(): log.append((k,'blank' if not s.any() else 'uni',-1,-1)); continue
        bits='01'+''.join('1' if x else '0' for x in u[::-1])+''.join('0' if x else '1' for x in f[::-1])
        nby=len(bits)//8; pat=int(bits[:nby*8],2).to_bytes(nby,'big')
        q=d.find(pat,pos); 
        if u.any(): tot+=1
        if q>=0: found+=1; pos=q+nby; log.append((k,'m1',q,len(bits)))
        else: log.append((k,'?%d'%u.sum(),-1,-1))
    out.append((b,i,W,H,log)); print(b[-9:],i,'bands',nb,'found',found,'of with-uniform',tot,'blank',sum(x[1]=='blank' for x in log), 'other',[x[:2] for x in log if x[1][0]=='?'][:6])
pickle.dump(out,open('/s/out/loc.pkl','wb'))
