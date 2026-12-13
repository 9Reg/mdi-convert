"""Element paths of the ink XML with attribute names; attribute values only where they are numbers. No text. usage: xmlshape.py <blob>..."""
import sys,os,collections,re; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *
import xml.etree.ElementTree as E
c=collections.Counter(); vals=collections.defaultdict(collections.Counter)
for f in sys.argv[1:]:
    x=nodes(blob(open(f,'rb').read())[2]['InkStream'])[1]; seen=set()
    def go(e,p):
        p=p+'/'+e.tag.split('}')[-1]; c[p]+=1
        for k,v in e.attrib.items():
            k=k.split('}')[-1]; vals[p+'@'+k][v if re.fullmatch(r'-?[\d.]+(E-?\d+)?',v) and len(v)<9 else 'not a short number, %d chars'%len(v)]+=1
        if e.text and e.text.strip(): t=e.text.strip(); vals[p+' text']['number' if re.fullmatch(r'-?[\d.]+',t) else 'bool' if t in('true','false','0','1') else 'base64:' if t.startswith('base64:') else 'other, %d chars'%len(t)]+=1
        for k in e: go(k,p)
    go(E.fromstring(x),'')
for k in sorted(c): print(c[k],k)
for k in sorted(vals):
    v=vals[k]; print(k,len(v),v.most_common(4))
