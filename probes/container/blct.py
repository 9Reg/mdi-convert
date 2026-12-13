import struct,glob,collections,zlib,subprocess,re,os,sys
S=sys.argv[1]
import os; R=os.environ['MEDIA']
C=collections.Counter; st=C(); bl=C()
def bits(b): return ''.join(f'{x:08b}' for x in b)
def blc(b,nm):
    h,w=struct.unpack_from('<II',b,8); raw=bytes(24)+b
    open(nm+'.raw','wb').write(struct.pack('<III',w,h,len(raw))+raw+bytes(w*h))
    x=subprocess.run([S+'/blc',nm+'.raw','VERB=3'],env=dict(os.environ,DUMP=nm+'.im'),capture_output=True,text=True).stdout.splitlines()[-1]
    return w,h,open(nm+'.im','rb').read(),re.search(r'end (\d+) of (\d+)',x).groups()
for f in sorted(glob.glob(R+'/*.mdi')):
    m=open(f,'rb').read(); o=struct.unpack_from('<I',m,4)[0]; pg=0
    while o:
        k=struct.unpack_from('<H',m,o)[0]; T={}
        for i in range(k):
            t,ty,c,v=struct.unpack_from('<HHII',m,o+2+12*i); T[t]=v if ty!=3 or c>2 else v&0xffff
        if T[259]==34718:
            d=m[T[273]+24:T[273]+T[279]]; bl[d[2:6]]+=1
            if d[2:6]==b'BLCT':
                n=struct.unpack_from('<I',d,44)[0]; of=[struct.unpack_from('<I',d,48+4*i)[0] for i in range(n)]; st['pgidx==page %s'%(struct.unpack_from('<I',d,36)[0]==pg)]+=1; st[('36',struct.unpack_from('<I',d,36)[0],'ifd page',pg)]+=1; st[('40',struct.unpack_from('<I',d,40)[0])]+=1
                st[('first off',of[0])]+=1; st[('order',tuple(d[x:x+4].decode() for x in of))]+=1
                of.append(len(d)); SS={d[a:a+4].decode():d[a:b] for a,b in zip(of,of[1:])}
                st['offsets increase']+=all(a<b for a,b in zip(of,of[1:])); st[('hdr 16-17,18-19',d[16:20].hex())]+=1
                for q in ('RESI','PAGE'): pass
                r=SS['RESI']; h,w=struct.unpack_from('<II',r,16); st[('RESI == page',(w,h)==(T[256],T[257]), 'prefix',r[8:14].hex(),'bytes14-15',r[14:16].hex())]+=1
                w,h,im,e=blc(r[8:],S+'/t'); st[('RESI end',e[0]==e[1])]+=1
                p=SS['PAGE']; w,h,im,e=blc(p[9:],S+'/t'); last=[x for x in range(w) if im[(h-1)*w+x]]; st[('PAGE w h',w,h,'u8',p[8],'cols after last marker',w-1-last[-1],'markers',len(last),'end',e[0]==e[1],'top-blank shapes',0)]+=1
                prev=-1;zero=nob=0
                for x in last:
                    zero+= x-prev-1==0; nob+= not any(im[y*w+c] for y in range(h-1) for c in range(prev+1,x)); prev=x
                st[('zero-width shapes',zero,'no-black shapes',nob)]+=1
                b=SS['BITV']; N=struct.unpack_from('<I',b,8)[0]; B=bits(b[12:]); st[('BITV bytes == ceil',len(b)-12==(N+7)//8,'spare ones',B[N:].count('1'))]+=1
                st[('BITV len',struct.unpack_from('<I',b,4)[0]==len(b)-12)]+=1
                ptr=SS['PTRS']; z=struct.unpack_from('<I',ptr,8)[0]; fl=ptr[12]; st[('PTRS zeros ok',z==B[:N].count('0'),'flag',fl)]+=1
                q=17 if fl else 13
                if fl: st[('ones ok',struct.unpack_from('<I',ptr,13)[0]==B[:N].count('1'))]+=1
                nb=0
                while q<len(ptr):
                    a,c=struct.unpack_from('<II',ptr,q); x=zlib.decompressobj(); y=x.decompress(ptr[q+8:q+8+c]); st['zlib exact']+= len(y)==a and x.eof and not x.unused_data; q+=8+c; nb+=1
                    j=ni=0; esc=0
                    while j<len(y):
                        if y[j]<255: j+=1
                        else: j+=3; esc+=1
                        ni+=1
                    st['idx exact']+= j==len(y); st[('block',nb,'n idx ok',ni==(z if nb==1 else N-z),'escapes>0',esc>0)]+=1
                st[('blocks',nb,'flag',fl)]+=1
                ps=SS['POSI']; x0,y0,n1,l,n2=struct.unpack_from('<HHIII',ps,8); LB=bits(ps[24:24+(n2+7)//8]); st[('POSI N',n1==N,n2==N,'spare ones',LB[n2:].count('1'),'L',l,LB[:n2].count('1')==l,'first',LB[0])]+=1
                for j in [x for x in range(len(ps)) if ps[x:x+4]==b'BPGR']: st[('BPGR n',struct.unpack_from('<I',ps,j+12)[0])]+=1
                for k2,s in SS.items():
                    if k2!='BITV': st['len field ok']+= struct.unpack_from('<I',s,4)[0]==len(s)-8
        o=struct.unpack_from('<I',m,o+2+12*k)[0]; pg+=1
print(dict(bl))
for k in sorted(st,key=str): print(k,st[k])
