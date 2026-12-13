"""A marked 34718 page as marksin.py wants it: <layer (layer.py)> <key rgb (keypage.py)> <W> <out.rgb> <out.diff>. The key's few grey dots (g,g,g) and
(g,g,0), the converter's dither smoothing, are taken as the page's own."""
import sys,struct
l,k=(open(f,'rb').read() for f in sys.argv[1:3]); W=int(sys.argv[3]); u=bytearray(3*len(l)); d=open(sys.argv[5],'wb'); n=0
for i in range(len(l)):
    a=tuple(k[3*i:3*i+3]); g=a[0] if a[0]==a[1] and 0<a[0]<255 and a[2] in(0,a[0]) else 0 if l[i] else 255
    u[3*i:3*i+3]=bytes((g,g,g)); n+=a!=(g,g,g)
    if a!=(g,g,g): d.write(struct.pack('<II6B',i%W,i//W,g,g,g,*a))
open(sys.argv[4],'wb').write(u); print('differing',n)
