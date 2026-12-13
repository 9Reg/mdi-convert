"""Does the end test see the colour of a one-colour band? census.c as it is against census.c with that fill inverted, over every BLCR page of test-media.
usage: python3 -I -B onecolour.py <census.c> <test-media> <scratch folder>; counts only"""
import struct,glob,subprocess,sys,re,os
src,tm,work=sys.argv[1:4]; t=open(src).read(); a='flg[y] = !w; memset(im + y * P, !w, P);'
assert t.count(a)==1; open(work+'/inv.c','w').write(t.replace(a,'flg[y] = w; memset(im + y * P, w, P);'))
for c,o in((src,'as'),(work+'/inv.c','inv')): subprocess.run(['cc','-O2','-w','-o',work+'/'+o,c],check=True)
def run(x,s): return subprocess.run([work+'/'+x,'34718'],input=s,capture_output=True).stdout.decode()
n=A=I=bands=0
for f in sorted(glob.glob(tm+'/*.mdi')):
    m=open(f,'rb').read(); o=struct.unpack_from('<I',m,4)[0]
    while o:
        k=struct.unpack_from('<H',m,o)[0]; T={}
        for i in range(k):
            t,ty,c,v=struct.unpack_from('<HHII',m,o+2+12*i); T[t]=v if not(ty==3 and c==1) else v&0xffff
        s=m[T.get(273,0):T.get(273,0)+T.get(279,0)]
        if T.get(259)==34718 and s[26:30]==b'BLCR':
            x=run('as',s); n+=1; A+='blcr_end_exact' in x; I+='blcr_end_exact' in run('inv',s)
            q=re.search(r'mode10_1 (\d+)',x); bands+=int(q[1]) if q else 0
        o=struct.unpack_from('<I',m,o+2+12*k)[0]
print('BLCR pages',n,'one-colour bands',bands,'| end exactly: as they are',A,', with the fill of one-colour bands inverted',I)
