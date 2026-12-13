"""Render track 1: separability and 1-D factors of rkern.py's kernels. usage: rkshow.py (Docker)"""
import numpy as np
np.set_printoptions(linewidth=220,precision=4,suppress=True)
z=np.load('/s/out/kern.npz'); KL,KH,SL,SH=z['KL'],z['KH'],z['SL'],z['SH']
print('DC sum',KL[0].sum()/256)
K=KH.mean((0,1)); print('HP kernel spread over 16 block positions / se', [float(round(KH[:,:,i].std((0,1)).max(),4)) for i in range(16)])
for i in range(1,16):
    u,s,v=np.linalg.svd(K[i]); a=u[:,0]; b=v[0]
    if abs(a).max()>0: sg=np.sign(a[np.argmax(abs(a))]); a=a*sg; b=b*sg
    print('HP',i,(i%4,i//4),'sv',s[:3].round(4)); print('   y',a*np.sqrt(s[0])); print('   x',b*np.sqrt(s[0]))
for i in range(16):
    u,s,v=np.linalg.svd(KL[i]); a=u[:,0]; b=v[0]; sg=np.sign(a[np.argmax(abs(a))]); a=a*sg; b=b*sg
    print('LP',i,(i%4,i//4),'sv',s[:3].round(4)); 
    if i in (0,1,4,2,3,8,12,5): print('   y',(a*np.sqrt(s[0]))[4:44]); print('   x',(b*np.sqrt(s[0]))[4:44])
