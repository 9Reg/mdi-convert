import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__)); sys.path.insert(0,'/s/pylib')
import numpy as np
from PIL import Image
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
for pg in pages(sys.argv[1]):
    if pg['index']!=int(sys.argv[2]): continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    B=bands(d); T=[tiles(b) for b in B]
    m=np.array([[len(subs(t)[0][1]) for t in row] for row in T],float)
    np.save('/s/out/lenmap.npy',m)
    im=(255*(1-np.clip(np.log1p(m)/np.log1p(m.max()),0,1))).astype(np.uint8)
    Image.fromarray(im).resize((m.shape[1]*16,m.shape[0]),Image.NEAREST).save(sys.argv[3])
    print(m.shape)
