"""Choose and copy samples: the survey's f-number is the n-th readable MDI of the list; the blob must be found in the file before copying."""
import sys,os,re,glob,collections,subprocess
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *
sv,tsv,out=sys.argv[1:4]
L=[l.rstrip('\n').split('\t')[3] for l in open(tsv,encoding='utf8',errors='surrogateescape') if l.count('\t')==3 and '/Volumes/' in l]
F=collections.defaultdict(list); T=collections.defaultdict(set)
for f in glob.glob(sv+'/*t37686*'):
    n=int(re.search(r'f(\d+)-',os.path.basename(f))[1]); F[n].append(f)
    x=nodes(blob(open(f,'rb').read())[2]['InkStream'])[1]
    if b'<Text' in x: T[n].add('text')
    if b'<ScalarTransform' in x: T[n].add('scalar')
    for r,b in strokes(x):
        try: a=parse(b)['attrs'][0]; T[n].add(('hl' if a.get('rop')==9 else 'pen')+str(a.get('colorref',0)))
        except Bad: T[n].add('refused')
print('files',len(F),'pages',sum(map(len,F.values())),'kinds per file',dict(collections.Counter(k for s in T.values() for k in s)))
left=dict(T); chosen=[]; seen=set()
while left and len(chosen)<6:
    n=max(left,key=lambda n:(len(left[n]-seen),-len(F[n]))); chosen.append(n); seen|=left.pop(n)
k=0
for n in chosen:
    k+=1; p=L[n-1]; d=subprocess.run(['/bin/cat',p],capture_output=True,timeout=200).stdout; b=open(F[n][0],'rb').read()
    if b in d:
        q=os.path.join(out,'sample-marks-%d.mdi'%k); 
        if not os.path.exists(q): open(q,'wb').write(d)
        print('copied',k,len(d),'pages with marks',len(F[n]),sorted(T[n]))
    else: print('number',n,'blob not in the file: not copied')
