# Named text by the substitute rule, code points, letter bytes, report bytes, dash entries. `names.py SHAREDIR`. Counts only.
import os, sys, struct, zlib, re; sys.dont_write_bytecode = True
H = os.path.dirname(os.path.abspath(__file__)); sys.path[:0] = [os.path.join(H, '../vector-decode'), os.path.join(H, '../vector-text')]
import pages, fonts; from txt import text, known, pua
from collections import Counter, defaultdict
S = sys.argv[1] + '/'
SANS='arial|helvetica|tahoma|verdana|ms sans serif|microsoft sans serif|segoe ui|calibri|trebuchet ms|arial narrow|arial black|arial unicode ms|arial rounded mt bold|century gothic|franklin gothic medium|franklin gothic book|gill sans mt|tw cen mt|candara|corbel|lucida sans unicode|lucida sans|ms reference sans serif|comic sans ms|impact|system|agency fb'.split('|')
SERIF='times new roman|times|georgia|cambria|cambria math|constantia|garamond|palatino linotype|book antiqua|bookman old style|century|century schoolbook|ms serif|sylfaen|rockwell'.split('|')
MONO='courier new|courier|lucida console|consolas|ms gothic|ocr a extended|ocr-b'.split('|')
SYM=('wingdings','symbol','monotype sorts','wingdings 2','wingdings 3','webdings','marlett','mt extra','zapfdingbats','ms outlook','bookshelf symbol 7')
C=Counter(); PG=defaultdict(set); FC=defaultdict(set); CP=Counter(); cpp=defaultdict(set); B=Counter(); rep=Counter(); ndash=Counter(); C2=Counter()
def add(k,w,f=None): C[k]+=1; PG[k].add(w); f and FC[k].add(f)
face=lambda r: r[40:104].decode('utf-16le','replace').split('\0')[0]
for fi in range(448):
    F=None; rp=0
    for pi,t,h,e,un in pages.pages(S+'%03d.mdi'%fi):
        if F is None:
            r=fonts.stream(open(S+'%03d.mdi'%fi,'rb').read()); F={face(em) for _,_,em,_ in fonts.entries(r[2])} if r and r[1][3]==24 else set()
        for x in text(e):
            if not x[1]: continue
            rp+=32+3+sum(6 if c<32 or 0xd800<=c<0xe000 else len(chr(c).encode())+(c in(34,92)) for c in x[1])
            f=x[4]; w=(fi,pi); n=f['face'].lower(); pf=f['pf']
            if f['face'] in F:
                for c in x[1]:
                    if not x[3]&16:
                        b=0x120-(c&255) if c&255!=32 else 32
                        if b in(0x7f,0x81,0x8d,0x8f,0x90,0x9d) or b>255: B[hex(b)]+=1
                continue
            k='sans' if n in SANS else 'serif' if n in SERIF else 'mono' if n in MONO else 'symbol' if n in SYM else None
            if f['cs']==2: C2[(n in SYM, x[3]&16, known(f['face']) is not None, all(map(pua,x[1])))]+=1
            if k: add('table '+k,w,n)
            else: add('pitch '+('mono' if pf&3==1 or pf>>4==3 else 'serif' if pf>>4==1 else 'sans' if pf>>4==2 else 'default sans'),w,n)
            exp={'sans':2,'serif':1}.get(k)
            if k and pf>>4 and exp: add('table and family agree %s'%(exp==pf>>4),w,n)
            if n not in SYM and not x[3]&16:
                for c in x[1]:
                    k2='<250' if c<0x250 else 'greek cyr' if c<0x530 else '530-1fff' if c<0x1e00 else '1e00-20cf' if c<0x20d0 else '20d0-2fff' if c<0x2e80 else 'cjk' if c<0xe000 and not 0xd800<=c else 'pua' if c<0xf900 else 'other'
                    CP[k2]+=1; cpp[k2].add(w)
    rep[fi]=rp
    # EXTCREATEPEN entries
    for pi,t,h,e,un in pages.pages(S+'%03d.mdi'%fi):
        pos=0
        while pos+8<=len(e):
            ty,sz=struct.unpack_from('<2I',e,pos)
            if ty==95: ndash[struct.unpack_from('<I',e,pos+48)[0]]+=1
            pos+=sz
for k in sorted(C): print(k,C[k],'pages',len(PG[k]),'faces',len(FC[k]))
print({k:(v,len(cpp[k])) for k,v in CP.items()}); print('undefined b',B); print('charset 2 (sym face, glyph idx, known, pua)',C2); print('report max file bytes incl 32+3 each',max(rep.values())); print('dash entries',ndash)
