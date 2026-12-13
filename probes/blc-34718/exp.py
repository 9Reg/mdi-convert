# raw dumps for the C probe: strip payload and key bits (0/1 bytes), white=0
import sys; sys.path[:0]=['/s/pylib']
import numpy as np, struct
sys.path.insert(0,'/w'); from mdiwalk import pages
L={'sample-mdi-34718+34720-5':range(1,8),'sample-mdi-34718+34720-6':range(0,3),'sample-mdi-34718-1':[0],'reference-34718-1':[1],'sample-mdi-34718+34720-1':[1],'sample-mdi-34718+34720-2':[1],'sample-mdi-34718+34720-4':[3,4,9,10],'sample-mdi-34718+34720-3':[1,2]+list(range(4,21))}
for b in L:
  for p in pages('/m/%s.mdi'%b):
    i=p['index']
    if i not in L[b]: continue
    o,l=p['strips'][0]; d=p['data'][o:o+l]; W=p['tags'][256][0]; H=p['tags'][257][0]
    g=np.unpackbits(np.load('/s/out/%s-p%d.npy'%(b,i)),axis=1)[:,:W]
    with open('/s/out/%s-p%d.raw'%(b.replace('sample-mdi-34718','s').replace('+34720',''),i),'wb') as f:
        f.write(struct.pack('<III',W,H,l)+d+g.astype(np.uint8).tobytes())
