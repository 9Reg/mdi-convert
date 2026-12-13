import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
for p in sys.argv[1:]:
    for pg in pages(p):
        t=pg['tags']; print(os.path.basename(p),pg['index'],{k:(v if not isinstance(v,(bytes,)) else v[:16]) for k,v in t.items() if k not in(273,279)}, [(o,l) for o,l in pg['strips']][:3])
        for o,l in pg['strips'][:1]: print('  strip head', pg['data'][o:o+96].hex(' '))
