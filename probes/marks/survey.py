"""Survey of the MDI files (EP*\\0) named in a list, read only, one at a time: IFDs, tag ids per page compression, and the content of
tag 37686 and of any other tag not in the common set. No folder is ever walked or listed.
usage: survey.py <list> <private out folder>
  list: one path a line; or tab-separated lines whose last field is the path (raster-mdi-list.tsv).
Prints counts only. The private folder gets index.tsv (flushed line by line: line number, result, pages, size), tags.json and the blobs, named by
the line of the list (f00012-p3-t37686-c34720.bin). Run again on the same folder, it goes on after the last line done."""
import os,sys,struct,collections,json,signal
SZ={1:1,2:1,3:2,4:4,5:8,6:1,7:1,8:2,9:4,10:8,11:4,12:8,13:4}
COMMON={254,256,257,258,259,262,266,271,272,273,274,277,278,279,282,283,284,296,305,306,315,330,37679,37680,37681}
def pages(f):
    """open MDI -> [(compression, [(tag, type, count, raw value or None when common or over 16 MB)])]"""
    f.seek(0,2); size=f.tell()
    def rd(o,l):
        if o+l>size: raise ValueError('range')
        f.seek(o); return f.read(l)
    off=struct.unpack('<I',rd(4,4))[0]; seen=set(); P=[]
    while off and off not in seen and len(P)<10000:
        seen.add(off); c=struct.unpack('<H',rd(off,2))[0]
        if c>500: raise ValueError('tags')
        b=rd(off+2,12*c+4); comp=0; E=[]
        for i in range(c):
            t,ty,k,v=struct.unpack_from('<HHII',b,12*i); s=SZ.get(ty,1)*k
            if t==259: comp=struct.unpack_from('<H',b,12*i+8)[0]
            raw=None
            if t not in COMMON and s<=1<<24: raw=b[12*i+8:12*i+8+s] if s<=4 else rd(v,s)
            E.append((t,ty,k,raw))
        P.append((comp,E)); off=struct.unpack_from('<I',b,12*c)[0]
    return P
def main(lst,out):
    os.makedirs(out,exist_ok=True); ip=os.path.join(out,'index.tsv'); done={}
    if os.path.exists(ip):
        for l in open(ip): a=l.rstrip('\n').split('\t'); done[int(a[0])]=a[1]
    tp=os.path.join(out,'tags.jsonl')
    with open(ip,'a',buffering=1) as idx,open(tp,'a',buffering=1) as tags:
        for n,l in enumerate(open(lst,encoding='utf8',errors='surrogateescape'),1):
            p=l.rstrip('\r\n').split('\t')[-1]
            if n in done or not p.startswith('/'): continue
            signal.alarm(300); r='ok'; P=[]
            try:
                with open(p,'rb') as f:
                    if f.read(4)!=b'EP*\0': r='not MDI'
                    else:
                        P=pages(f)
                        for g,(c,E) in enumerate(P):
                            for t,ty,k,raw in E:
                                if raw is not None: open(os.path.join(out,'f%05d-p%d-t%d-c%d.bin'%(n,g,t,c)),'wb').write(raw)
                            tags.write(json.dumps([n,g,c,[(t,ty,k) for t,ty,k,_ in E]])+'\n')
            except (OSError,ValueError,struct.error,TimeoutError) as e: r='bad '+type(e).__name__
            finally: signal.alarm(0)
            idx.write('%d\t%s\t%d\n'%(n,r,len(P)))
    R=collections.Counter(l.split('\t')[1] for l in open(ip)); T=collections.Counter(); X=collections.Counter(); F=collections.defaultdict(set); C=collections.Counter()
    for l in {l for l in open(tp)}:
        n,g,c,E=json.loads(l); C[c]+=1
        for t,ty,k in E:
            T[t]+=1
            if t not in COMMON: X[t,c]+=1; F[t].add(n)
    print('lines',dict(R),'pages by compression',dict(C)); print('tags',sorted(T.items()))
    for (t,c),n in sorted(X.items()): print('extra tag',t,'compression',c,'pages',n,'files of the tag',len(F[t]))
if __name__=='__main__':
    def late(*a): raise TimeoutError
    signal.signal(signal.SIGALRM,late); main(*sys.argv[1:3])
