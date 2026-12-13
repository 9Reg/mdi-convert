/* BLCT step 7: every place where a mark's shape lies wholly inside the key's black. usage: blct_place pgN.bin maxextra > placeN.txt
 line: mark n: x bottom extra (extra = black of the key in the box that is neither shape nor residue) */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
typedef unsigned char u8; typedef uint64_t u64;
static int W,H,N,ws; static u64*K,*R;
static inline u64 get(u64*b,int y,int x,int n){ /* n<=64 bits at x, MSB first, zero outside */
 if(x>=W)return 0; u64*r=b+(long)y*ws+(x>>6); int s=x&63; u64 v=r[0]<<s; if(s)v|=r[1]>>(64-s); return n==64?v:v&~(~0ULL>>n); }
int main(int c,char**v){ FILE*f=fopen(v[1],"rb"); int mx=atoi(v[2]); int hd[3]; fread(hd,4,3,f); W=hd[0];H=hd[1];N=hd[2]; ws=W/64+3;
 u8*t=malloc((long)W*H); K=calloc((long)ws*(H+1),8);R=calloc((long)ws*(H+1),8);
 for(int z=0;z<2;z++){ fread(t,1,(long)W*H,f); u64*b=z?R:K; for(int y=0;y<H;y++)for(int x=0;x<W;x++)if(t[(long)y*W+x])b[(long)y*ws+(x>>6)]|=1ULL<<(63-(x&63)); }
 for(int m=0;m<N;m++){ int wh[2]; fread(wh,4,2,f); int w=wh[0],h=wh[1]; u8*g=malloc(w*h); fread(g,1,w*h,f); u64 S[200][2]; int blk=0; memset(S,0,sizeof S);
  for(int y=0;y<h;y++)for(int x=0;x<w;x++)if(g[y*w+x]){S[y][x>>6]|=1ULL<<(63-(x&63));blk++;}
  int nc=0; printf("%d %d %d %d:",m,w,h,blk);
  for(int y=0;y+h<=H;y++)for(int x=0;x+w<=W;x++){ int r=h/2; /* middle row first */
   if((S[r][0]&~get(K,y+r,x,64))||(S[0][0]&~get(K,y,x,64))||(S[h-1][0]&~get(K,y+h-1,x,64)))continue;
   int ok=1,ex=0; for(int i=0;i<h&&ok;i++){ int n0=w<64?w:64; u64 k0=get(K,y+i,x,n0); if(S[i][0]&~k0){ok=0;break;} ex+=__builtin_popcountll(k0&~S[i][0]&~get(R,y+i,x,n0));
     if(w>64){u64 k1=get(K,y+i,x+64,w-64); if(S[i][1]&~k1){ok=0;break;} ex+=__builtin_popcountll(k1&~S[i][1]&~get(R,y+i,x+64,w-64));}
     }
   /* shape pixels on residue */
   if(!ok||ex>mx+blk/5)continue; int on=0; for(int i=0;i<h;i++){on+=__builtin_popcountll(S[i][0]&get(R,y+i,x,64)); if(w>64)on+=__builtin_popcountll(S[i][1]&get(R,y+i,x+64,64));}
   if(on>blk/4)continue;
   if(nc++<400)printf(" %d,%d,%d,%d",x,y+h-1,ex,on); }
  printf(" |%d\n",nc); free(g); }
}
