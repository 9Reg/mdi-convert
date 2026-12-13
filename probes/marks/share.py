"""Surveyed 37686 blobs (names f<file>...-t37686-c<kind>.bin): what census.py, text.py and xmlshape.py do not count: prefix and tail, node shape, boxes, ISF tag
order, the largest of everything capped, and the layout of the scaled notes. Counts and sizes only. usage: share.py <Tahoma.ttf> <blob>..."""
import sys,os,collections,re,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *
import isf,packet,text
import xml.etree.ElementTree as E
def font(p):
    b=open(p,'rb').read(); T={b[12+16*i:16+16*i]:struct.unpack_from('>I',b,20+16*i)[0] for i in range(struct.unpack_from('>H',b,4)[0])}
    em,=struct.unpack_from('>H',b,T[b'head']+18); nh,=struct.unpack_from('>H',b,T[b'hhea']+34); o=T[b'cmap']; cm={}
    for i in range(struct.unpack_from('>H',b,o+2)[0]):
        pl,en,f=struct.unpack_from('>HHI',b,o+4+8*i); s=o+f
        if (pl,en)!=(3,1) or struct.unpack_from('>H',b,s)[0]!=4: continue
        n=struct.unpack_from('>H',b,s+6)[0]//2; g=lambda k,j:struct.unpack_from('>H',b,s+14+2*k*n+2*j+(2 if k else 0))[0]
        for j in range(n):
            for c in range(g(1,j),g(0,j)+1):
                if c==65535: continue
                r=g(3,j); q=s+16+6*n+2*j+r+2*(c-g(1,j)); cm[c]=(c+g(2,j))&65535 if not r else (struct.unpack_from('>H',b,q)[0]+g(2,j))&65535
    return lambda ch:struct.unpack_from('>H',b,T[b'hmtx']+4*min(cm.get(ord(ch),0),nh-1))[0]/em*125   # 9/72 inch = 125 units
W=font(sys.argv[1]); wd=lambda s:sum(map(W,s))
def plain(rtf):
    out=['']; skip=[False]
    for m in text.TOK.finditer(rtf):
        if m[4]==b'{': skip.append(skip[-1])
        elif m[4]: skip.pop()
        elif m[1]:
            if m[1] in(b'fonttbl',b'colortbl',b'generator'): skip[-1]=True
            elif m[1]==b'par' and not skip[-1]: out.append('')
        elif m[0][:2]==b"\\'": out[-1]+='' if skip[-1] else bytes([int(m[0][2:],16)]).decode('cp1252')
        elif m[3]==b'*': skip[-1]=True
        elif m[5] and not skip[-1]: out[-1]+=m[5].decode('cp1252')
    return out[:-1] if out[-1]=='' else out
def lines(P,w):
    n=big=0
    for p in P:
        n+=1; x=0.
        for t in re.findall(r'\S+|\s+',p):
            v=wd(t)
            if not t.isspace() and x and x+v>w: n+=1; x=0.
            big+=not t.isspace() and v>w; x+=v
    return n,big
c=collections.Counter(); mx=collections.Counter(); tot=collections.defaultdict(collections.Counter); scaled=[]; fit=collections.Counter()
for a in sys.argv[2:]:
    k=os.path.basename(a); F=re.match(r'f\d+',k)[0]; kind=re.search(r'-c(\d+)',k)[1]; raw=open(a,'rb').read(); h,n,S=blob(raw); s=S['InkStream']; p,x,t=nodes(s)
    c['prefix',p[:8].hex(),p[16:24].hex(),'tail',t.hex()]+=1; c['xml ascii',all(q<128 for q in x),'declaration',b'<?' in x,'entity',b'&' in x,'comment or CDATA',b'<!' in x]+=1
    R=E.fromstring(x); tag=lambda e:e.tag.split('}')[-1]; g={'pages':1,'nodes':0,'points':0,'chars':0,'inflated':n,'packed':len(raw),'xml':len(x),'InkStream':len(s)}
    for e in R:
        if tag(e) in('Version','LanguageID','EmusPerHostUnit','SegmentLineHeight'): c[tag(e),e.text]+=1
    dep=lambda e:1+max(map(dep,e),default=0); mx['depth']=max(mx['depth'],dep(R))
    for nd in [e for e in R if tag(e)=='Content'][0]:
        g['nodes']+=1; ch=[tag(e) for e in nd]; hc=[e for e in nd if tag(e)=='HostedContent'][0]; kd=tag(hc[0]); c['children',kd,' '.join(ch),len(hc)]+=1
        c['guid',kd,[e.text for e in nd if tag(e)=='Guid'][0][1:9]]+=1
        B,H=[[int([e for e in nd if tag(e)==q][0].attrib[z]) for z in('X','Y','Width','Height')] for q in('BoundingRect','HostedBoundingRect')]
        M=[e for e in nd if tag(e)=='ScalarTransform']; c['box',kd,'transform',bool(M)]+=1; m={int(q.split('}')[-1][3:]):float(v) for q,v in M[0].attrib.items()} if M else {1:1,3:0,5:1,6:0}
        if kd!='InkStroke':
            r=lambda v:int(v//1+(v%1>=.5)); z=(m[1]*H[0]+m[3],m[5]*H[1]+m[6],m[1]*H[2],m[5]*H[3]); c['box = transform of hosted',kd,'scaled' if (m[1],m[5])!=(1,1) else 'not scaled','largest error %.1f'%max(abs(u-v) for u,v in zip(z,B))]+=1
            for j in (1,5): mx['factor']=max(mx['factor'],m[j])
            for j in (3,6): mx['shift']=max(mx['shift'],abs(m[j]))
        d=base64.b64decode(hc[0].text[7:]); mx['base64 decoded '+kd]=max(mx['base64 decoded '+kd],len(d))
        if kd=='InkStroke':
            q=isf.parse(d); st=q['strokes'][0]; A=packet.points(st,len(q['desc'])); f=q['tr'][0]; g['points']+=st['n']; mx['points of a stroke']=max(mx['points of a stroke'],st['n'])
            for u,v in zip(A[0],A[1]): mx['point at 400 dpi']=max(mx['point at 400 dpi'],abs(f[0]*u+f[4])*400/2540,abs(f[3]*v+f[5])*400/2540)
            i=isf.mbe(d,0)[1]; i=isf.mbe(d,i)[1]; o=[]
            while i<len(d):
                t2,i=isf.mbe(d,i); o.append(t2)
                if t2 in(16,17,18,20,21): i+={16:24,17:4,18:8,20:8,21:16}[t2]
                else: n2,i=isf.mbe(d,i); i+=n2
            c['ISF tags',' '.join(map(str,o))]+=1
        if kd=='Text':
            e=d.find(b'\0',12); col,op=struct.unpack_from('<2I',d,4); P=plain(d[12:e]); g['chars']+=sum(map(len,P)); c['note','fill %06x'%col,'opacity',op,kind]+=1; c['note','last byte is the zero',e==len(d)-1]+=1
            L=lambda w:lines(P,w-60); a1,b1=L(H[2]); fit['notes']+=1; fit['wrap beyond paragraphs']+=a1>len(P); fit['a word wider than the box']+=b1>0; fit['fit the height']+=a1*151<=H[3]
            if a1==1: mx['least spare width of a one-line note']=min(mx.get('least spare width of a one-line note',1e9),H[2]-wd(P[0]))
            if m[1]!=1 or m[5]!=1: scaled.append((kind,m[1],m[5],op,'hosted',H[2],H[3],'box',B[2],B[3],'paragraphs',len(P),'text width %d'%max(map(wd,P)),'lines in hosted',a1,'height %d'%(a1*151),'lines in box',L(B[2])[0],'height %d'%(L(B[2])[0]*151),'words too wide',b1,L(B[2])[1]))
    for q,v in g.items(): mx[q+' a page']=max(mx[q+' a page'],v); tot[F][q]+=v; tot['kind '+kind][q]+=v
print('blobs',sum(v['pages'] for q,v in tot.items() if q[0]=='f'),'files',sum(q[0]=='f' for q in tot),'| most in one file:',{q:max(v[q] for k,v in tot.items() if k[0]=='f') for q in g})
for k in sorted(tot):
    if k[0]=='k': print(k,dict(tot[k]))
for k in sorted(mx): print('largest',k,round(mx[k],3))
print('notes, Tahoma 9 pt, side margin 30, line 151:',dict(fit))
for s in sorted(scaled): print('scaled note:',*s)
for k,v in sorted(c.items(),key=str): print(v,*k)
