import sys,re
d=open(sys.argv[1],'rb').read()
i=d.find(b'/DCTDecode'); 
if i<0: sys.exit('no DCT')
s=d.find(b'stream',i); s=d.find(b'\n',s)+1
e=d.find(b'endstream',s)
j=d[s:e]
k=j.rfind(b'\xff\xd9'); j=j[:k+2]
open(sys.argv[2],'wb').write(j); print('jpeg bytes',len(j))
