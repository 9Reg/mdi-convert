import sys,struct,numpy as np
from tiles import strip34720,bands,tiles
from simple import subs
base,pg=sys.argv[1],int(sys.argv[2])
d=strip34720('/m/%s.mdi'%base,pg); B=bands(d); H,W=struct.unpack_from('<II',d,60); TW=256
K=np.load('/s/out/%s-p%d.npy'%(base,pg)).astype(float)
Y=(K[:,:,0]+2*K[:,:,1]+K[:,:,2])/4
grey=(K[:,:,0]==K[:,:,1]).mean(); print('grey frac',grey)
n=0; seen=set()
for b,bd in enumerate(B):
    y0=H-16*(b+1)
    if y0<0: continue
    for t,x in enumerate(tiles(bd)):
        if isinstance(x,tuple): continue
        s=subs(x)
        if not s or s[0][0]!=16 or (t+1)*TW>W: continue
        if s[0][1] in seen: continue
        seen.add(s[0][1])
        m=Y[y0+3:y0+13,t*TW:(t+1)*TW].reshape(10,16,16)[:,:,3:13].mean((0,2))
        dc=(m+0.5-128)/0.65107
        bb=''.join('{:08b}'.format(v) for v in s[0][1]); u=len(bb[3:])-len(bb[3:].lstrip('1'))
        print(s[1][0],s[2][0],'|',u,bb[3+u:5+u],bb[5+u:]); print('    ',' '.join('%.1f'%v for v in dc))
