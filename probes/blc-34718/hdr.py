import sys,os,struct
sys.path.insert(0,os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','ptc-34720'))
from mdiwalk import pages
M=sys.argv[1].rstrip('/')+'/'
for b in ['sample-mdi-34718-1','reference-34718-1','sample-mdi-34718+34720-1','sample-mdi-34718+34720-2','sample-mdi-34718+34720-4','sample-mdi-34718+34720-3']:
    for p in pages(M+b+'.mdi'):
        t=p['tags']
        if t.get(259,[0])[0]!=34718: continue
        o,l=p['strips'][0]; d=p['data'][o:o+l]
        print(b[-9:],p['index'],t.get(256),t.get(257),t.get(262),t.get(258),t.get(266),l, sorted(x for x in t if x not in(256,257,258,259,262,273,277,278,279)))
        print('   ',d[:128].hex(' ',4)); print('   tail',d[-24:].hex())
