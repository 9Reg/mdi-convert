import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages,struct,zlib,re
from collections import Counter,defaultdict
L=open(sys.argv[2]).read().split('\n')
C=Counter(); Px=defaultdict(set); done={}
def K(*a): C[a]+=1; Px[a].add(fi)
for fi,pi,t,h,z in pages.load(sys.argv[1]):
    e=zlib.decompress(z)
    if fi not in done:
        d=done[fi]=open(L[fi],'rb').read()
        K('raw file: sfnt tags', all(x in d for x in (b'glyf',b'loca',b'head')), 'CFF/Type1', b'%!PS-Adobe' in d or b'CFF ' in d)
    d=done[fi]; K('EMF: glyf+loca', b'glyf' in e and b'loca' in e,'%!PS',b'%!PS-Adobe' in e)
    p=0;n=0;nfonts=set();cur=None;fo={};seq=[]
    while p<len(e):
        ty,sz=struct.unpack_from('<II',e,p)
        if ty==82: fo[struct.unpack_from('<I',e,p+8)[0]]=e[p+40:p+104]; K('font charset1 PUA?') if 0 else 0
        elif ty==37: cur=fo.get(struct.unpack_from('<I',e,p+8)[0],cur)
        elif ty==84:
            nc,os=struct.unpack_from('<2I',e,p+44); cu=struct.unpack_from('<%dH'%nc,e,p+os)
            if any(0xf020<=c<=0xf0ff for c in cu):
                n+=sum(0xf020<=c<=0xf0ff for c in cu); nfonts.add(cur); seq+=[(cur,c) for c in cu]
        p+=sz
    if n>200:
        m=0
        for f in nfonts:
            mx=[c for g,c in seq if g==f]; first=list(dict.fromkeys(mx)); m+= sorted(first)==list(range(min(first),max(first)+1)); 
        K2='first codes in rising order'; K('PUA page: codes of each font a block from F020/21', sum(min(c for g,c in seq if g==f) in (0xf020,0xf021) for f in nfonts)/len(nfonts)>.8)
        if 37679 in t:
            a,l=t[37679]; tx=d[a+6:a+l]; al=sum(48<=x<58 or 65<=x<91 or 97<=x<123 for x in tx); ns=sum(x>32 for x in tx)
            K('37679 against PUA codes: printable chars / codes, tenths', int(10*ns/n)); K('37679: letters and digits among its printable, tenths', int(10*al/max(1,ns)))
            K('37679: commonest letter is e, t, a, o, i, n or s', Counter(x|32 for x in tx if 65<=x<123).most_common(1)[0][0] in b'etaoins' if al else None)
        fa=[f.decode('utf-16le','replace').split('\0')[0] for f in nfonts if f]; 
        for f in fa: K('PUA face: length',len(f) if len(f)<12 else '12+','digits inside',any(ch.isdigit() for ch in f),'letters',any(ch.isalpha() for ch in f))
for a in sorted(C,key=str): print(C[a],len(Px[a]),'|',*a)
