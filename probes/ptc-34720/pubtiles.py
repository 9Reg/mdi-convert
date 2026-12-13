import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__)); sys.path.insert(0,'/s/pylib')
import numpy as np
from PIL import Image
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
p=sys.argv[1]; im=np.asarray(Image.open(sys.argv[2]).convert('RGB')).astype(int)
print('tif',im.shape)
for pg in pages(p):
  for o,l in pg['strips']:
    d=pg['data'][o:o+l]; H,W=struct.unpack_from('<II',d,60); tw=struct.unpack_from('<H',d,84)[0]
    print('page',pg['index'],'H',H,'W',W,'tw',tw, 'tags',{k:v for k,v in pg['tags'].items() if k in(256,257,330)})
    if (H,W)!=im.shape[:2]: continue
    for bi,b in enumerate(bands(d)):
      for ti,t in enumerate(tiles(b)):
        s=subs(t); blk=im[bi*16:bi*16+16, ti*tw:ti*tw+tw]
        mn=blk.reshape(-1,3).mean(0); sd=blk.reshape(-1,3).std(0)
        if bi<6 or s[0][0]<=40: print(' b%d t%d counts %s lens %s mean %s sd %s Y %s'%(bi,ti,[x[0] for x in s],[len(x[1]) for x in s],mn.round(1),sd.round(1),s[0][1][:12].hex()))
