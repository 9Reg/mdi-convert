import struct,sys
name,y,a,b=sys.argv[1],*map(int,sys.argv[2:5])
raw=open('out/%s.raw'%name,'rb').read(); W,H,l=struct.unpack('<III',raw[:12]); key=raw[12+l:]
for yy in range(y-2,y+2): print(yy,[x for x in range(1,W) if key[yy*W+x]!=key[yy*W+x-1] and a<=x<=b])
