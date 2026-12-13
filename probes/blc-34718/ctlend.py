"""Controls on blc.c: BLCR pages (of out/*.raw) that end on their last byte with one constant moved. usage: ctlend.py <folder of blc.c>; compiles into ./v_*"""
import subprocess,glob,sys,re,os
from concurrent.futures import ThreadPoolExecutor as T
S=sys.argv[1]; src=open(S+'/blc.c').read(); base=[7,7,6,5,5,4,3,3,2,1,0]
def build(tag,s):
    p=f"./v_{tag}"; open(p+'.c','w').write(s); subprocess.run(['cc','-O2','-w','-o',p,p+'.c'],check=True); return p
def var(i,v):
    t=list(base); t[i]=v; return src.replace('{7,7,6,5,5,4,3,3,2,1,0,0,0}','{'+','.join(map(str,t))+',0,0}')
jobs=[('base',build('base',src),[])]
for i in range(11):
    for d in (-1,1):
        v=base[i]+d
        if 0<=v<=7: jobs.append((f"start[{i}]={v}",build(f"s{i}_{v}",var(i,v)),[]))
b=jobs[0][1]
for c in (208,222,223,225,226,239,240): jobs.append((f"cap {c}",b,[f"CAP={c}"]))
jobs.append(('flags n only',b,['PADF=0'])); jobs.append(('K0=2',b,['K0=2'])); jobs.append(('OUT edge',b,['OUT=3'])); jobs.append(('QMAX 6',b,['QMAX=6']))
for t,o in (('pad to 1 (none)',['PM=1']),('pad to 4',['PM=4']),('pad to 16',['PM=16']),('pad to 32',['PM=32']),('pad to 128',['PM=128']),('pad white',['PV=1']),('pad black',['PV=2']),('pad predicted',['PV=3']),('pad 2 left',['PV=4']),('pads leave predictors',['PQ=0'])): jobs.append((t,b,o))
F=[f for f in glob.glob('out/*.raw') if open(f,'rb').read(42)[38:42]==b'BLCR']
def run(j):
    ok=0
    for f in F:
        o=subprocess.run([j[1],f,'PERCTX=1','QI=-1','VERB=3']+j[2],capture_output=True,text=True).stdout.splitlines()[-1]
        m=re.search(r'end (\d+) of (\d+)',o); ok+=m[1]==m[2]
    return f"{j[0]}: {ok}/{len(F)}"
print('; '.join(T(8).map(run,jobs)))
