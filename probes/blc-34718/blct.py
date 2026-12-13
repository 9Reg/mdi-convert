"""BLCT (the token variant of 34718): splits a strip into its five sections, decodes what is known, prints numbers only (no page content).
usage: blct.py <blc binary> <page>.raw ...   (exp.py's format; writes t-*.raw and *.im into the current folder)"""
import sys,struct,zlib,subprocess,os,re
blc=sys.argv[1]
u32=lambda b,q:struct.unpack_from('<I',b,q)[0]
for f in sys.argv[2:]:
    r=open(f,'rb').read(); W,H,l=struct.unpack('<III',r[:12]); d=r[12+24:12+l]      # offsets count from strip byte 24
    assert d[2:6]==b'BLCT'; n=u32(d,44); o=[u32(d,48+4*i) for i in range(n)]+[len(d)]; S={d[o[i]:o[i]+4].decode():d[o[i]:o[i+1]] for i in range(n)}
    print(os.path.basename(f),W,H,'page',u32(d,36),'sections',{k:len(v) for k,v in S.items()},'bad length',[k for k,v in S.items() if u32(v,4)+8+4*(k=='BITV')!=len(v)])
    s=S['BITV']; N=u32(s,8); bits=''.join(f'{x:08b}' for x in s[12:])[:N]; print('  BITV bits',N,'ones',bits.count('1'))
    s=S['PTRS']; fl=s[12]; q=13; out=[]
    if fl: out.append(('count',u32(s,q))); q+=4
    while q+8<=len(s):
        a,c=u32(s,q),u32(s,q+4); z=zlib.decompress(s[q+8:q+8+c]); out.append((a,len(z),min(z),max(z))); q+=8+c
    print('  PTRS first',u32(s,8),'flag',fl,out,'end',q,'of',len(s))
    for k,q in (('RESI',8),('PAGE',9)):
        s=S[k]; h,w=u32(s,q+8),u32(s,q+12); t=f'./t-{k}.raw'; b=bytes(24)+s[q:]; open(t,'wb').write(struct.pack('<III',w,h,len(b))+b+bytes(w*h))
        x=subprocess.run([blc,t,'VERB=3'],env=dict(os.environ,DUMP=t[:-3]+'im'),capture_output=True,text=True).stdout.splitlines()[-1]
        m=re.search(r'end (\d+) of (\d+)',x); print('  ',k,w,h,'end',m[1],'of',m[2],'bytes 30-31',s[q+6:q+8].hex())
        if k=='PAGE':
            im=open(t[:-3]+'im','rb').read(); L=[x for x in range(w) if im[(h-1)*w+x]]
            print('   black in last row',len(L),'last at',L[-1],'of',w,'in the row above',sum(im[(h-2)*w:(h-1)*w]),'widths',min(b-a for a,b in zip([-1]+L,L)),'to',max(b-a for a,b in zip([-1]+L,L)),
                  '; of those columns, otherwise blank',sum(not any(im[y*w+x] for y in range(h-1)) for x in L),'; other blank columns',sum(not any(im[y*w+x] for y in range(h-1)) for x in range(w))-len(L))
    s=S['POSI']; print('  POSI',struct.unpack('<HH',s[8:12]),'marks',u32(s,12),'lines',u32(s,16),'then bits',u32(s,20)); q=24+(u32(s,20)+7)//8
    v=''.join(f'{x:08b}' for x in s[24:q])[:u32(s,20)]; print('   ones',v.count('1'))
    i=[j for j in range(len(s)) if s[j:j+4]==b'BPGR']
    for a,b in zip(i,i[1:]+[len(s)+4]): print('   BPGR at',a-4,struct.unpack('<HH',s[a-4:a]),struct.unpack('<III',s[a+4:a+16]),'data bytes',b-4-(a+16))
    print('   bit vector ends',q)
