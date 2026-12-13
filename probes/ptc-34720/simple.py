import sys,os,struct,glob
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
def subs(t):
    i=2; out=[]
    while i+4<=len(t) and len(out)<3:
        n,c=struct.unpack_from('<HH',t,i)
        if n<4 or i+n>len(t): return None
        out.append((c,t[i+4:i+n])); i+=n
    return out if i==len(t) else None
if __name__=='__main__':
    seen={}; bad=0; tot=0
    for p in sorted(glob.glob('/m/*.mdi'))+sorted(glob.glob('/s/web/ia/*.mdi')):
      for pg in pages(p):
        for o,l in pg['strips']:
          d=pg['data'][o:o+l]
          if d[:8]!=b'PTC+MSHM': continue
          for b in bands(d):
            for t in tiles(b):
              if isinstance(t,tuple): continue
              s=subs(t); tot+=1
              if s is None: bad+=1; continue
              if s[0][0]==16 and s[1][0]==0 and s[2][0]==0:
                  k=s[0][1]; seen[k]=seen.get(k,0)+1
    print('tiles',tot,'substream-parse failures',bad)
    for k,v in sorted(seen.items(),key=lambda x:-x[1])[:25]: print(v,len(k),k.hex())
