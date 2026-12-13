"""Own count of the spec's author: every stroke of the six marked samples decoded by ink, isf, packet. usage: verify.py <test-media>; counts only"""
import sys,os,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import survey,ink,isf,packet
c=collections.Counter(); A=collections.Counter()
for nm in ['sample-marks-%d'%i for i in range(1,6)]+['sample-mdi-34718+34720-3']:
    with open(os.path.join(sys.argv[1],nm+'.mdi'),'rb') as f:
        for comp,E in survey.pages(f) if f.read(4)==b'EP*\0' else []:
            for t,ty,k,raw in E:
                if t!=37686: continue
                h,n,s=ink.blob(raw); p,x,tail=ink.nodes(s['InkStream']); c['pages']+=1; c['text nodes']+=x.count(b'<Text>')
                c['container as 13.1']+=h[0]==2 and h[2:]==(1,0xffffffff,0) and h[1]==n and list(s)==['InkStream'] and p[:8].hex()=='0040000000000050' and p[16:].hex()[:16]=='0120010078563412' and tail.hex()=='000000ffff'
                for r,b in ink.strokes(x):
                    c['ISF']+=1
                    try:
                        q=isf.parse(b); assert len(q['strokes'])==len(q['tr'])==len(q['attrs'])==1
                        st=q['strokes'][0]; V=packet.points(st,len(q['desc'])); c['strokes to the byte']+=st['spare']==0; c['arrays']+=len(V); c['points']+=st['n']
                        A.update(a&63 for a in st['algos']); c['highlighter' if q['attrs'][0]['rop']==9 else 'pen']+=1
                    except Exception as e: c['refused']+=1
print(dict(c)); print('arrays by table',sorted(A.items()))
