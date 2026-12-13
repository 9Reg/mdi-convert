import sys
sys.path.insert(0,'/s/pylib')
from pypdf import PdfReader
for p in sys.argv[1:]:
    r=PdfReader(p)
    with open(p+'.txt','w') as f:
        for pg in r.pages: f.write(pg.extract_text()+'\n\f\n')
