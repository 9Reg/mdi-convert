import sys,os,struct,glob
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
for p in sorted(glob.glob('/m/*.mdi')):
  for pg in pages(p):
    if pg['tags'].get(259,[0])[0]!=34720: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    H,W=struct.unpack_from('<II',d,60)
    offs=[]; i=86; prev=-1
    while i+4<=l and len(offs)<100000:
        v=struct.unpack_from('<I',d,i)[0]
        if v<prev or v>l: break
        offs.append(v); prev=v; i+=4
    n=len(offs); tend=86+4*n
    print(os.path.basename(p)[-12:], pg['index'], 'H',H,'W',W,'n',n,'tabEnd',tend,'last',offs[-1],'len-86',l-86,'datalen-after-table',l-tend, 'H/n %.2f W/n %.2f'%(H/n,W/n), 'next4', d[tend:tend+12].hex())
