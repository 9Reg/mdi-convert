"""Every ink stroke of surveyed 37686 blobs: arrays, boxes, attributes, and the kinds of nodes. Counts only. usage: census.py <blob>..."""
import sys,os,collections,re; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *; import packet
c=collections.Counter(); isf=ok=0; worst=collections.Counter(); cols=collections.Counter()
for f in sys.argv[1:]:
    try: h,n,S=blob(open(f,'rb').read()); p,x,t=nodes(S['InkStream'])
    except Exception as e: c['blob failed',type(e).__name__]+=1; continue
    c['header',h[0],h[2],h[3],h[4],'size right',h[1]==n]+=1; c['streams',tuple(sorted(S))]+=1; c['tail',t.hex() if len(t)<9 else len(t)]+=1
    for r,b in strokes(x):
        isf+=1
        try:
            q=parse(b); c['strokes in the isf',len(q['strokes']),'transforms',len(q['tr']),'attr blocks',len(q['attrs']),'desc',tuple(q['desc']),'metrics',q['metrics'].hex() if q['metrics'] else '']+=1
            for s in q['strokes']:
                A=packet.points(s,len(q['desc'])); m=q['tr'][s['tr']] if q['tr'] else (1,0,0,1,0,0); a=q['attrs'][s['da']] if q['attrs'] else {}
                c['attrs',str(sorted(a.items()))]+=1
                for k,al in enumerate(s['algos']): c['array',min(k,2),'algorithm %02x'%al]+=1; c['table',al&63,'longest run',s['top'][k]]+=1
                c['spare bits zero',s['spare']==0]+=1; c['transform axis-aligned',m[1]==m[2]==0]+=1
                w=a.get('width',53); hh=a.get('height',w)
                P=[((u*m[0]+v*m[2]+m[4])/2.54,(u*m[1]+v*m[3]+m[5])/2.54) for u,v in zip(A[0],A[1])]; X=[u for u,v in P]; Y=[v for u,v in P]
                B=(min(X)-w/5.08,min(Y)-hh/5.08,max(X)+w/5.08,max(Y)+hh/5.08); G=(r[0],r[1],r[0]+r[2],r[1]+r[3])
                e=[u-v for u,v in zip(B,G)]; ok+=1; d=max(map(abs,e))
                worst['<=0.5' if d<=.5 else '<=1' if d<=1 else '<=2' if d<=2 else '<=5' if d<=5 else '>5']+=1
                c['side error (mil)',tuple(round(v) for v in e)]+=1
                c['points',min(1,s['n']),'single' if s['n']==1 else '']+=1
        except Bad as e: c['ISF refused',str(e)]+=1
print('blobs',len(sys.argv)-1,'ISF',isf,'strokes decoded to the byte',ok,'box error (1/1000 inch)',dict(worst))
for k,v in sorted(c.items(),key=str): print(v,k)
