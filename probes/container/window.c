#include "ptcfull.h"
int main(){ /* random plane of 10 bands, 6 macroblocks; change band k only; which bands' samples change? */
 Page q; memset(&q,0,sizeof q); q.nb=10; q.mw[0]=6; q.hdr=0xd567; srand(7); int n=10*6; q.A[0]=malloc(n*16*4); q.P[0]=malloc(n*256*4);
 for(int i=0;i<n*16;i++) q.A[0][i]=rand()%400-200; for(int i=0;i<n*256;i++) q.P[0][i]=rand()%400-200;
 int h,w; I*a=plane(&q,0,&h,&w); int k=5;
 for(int what=0;what<2;what++){ int32_t *sA=malloc(n*64),*sP=malloc(n*1024); memcpy(sA,q.A[0],n*64); memcpy(sP,q.P[0],n*1024);
  if(what==0) for(int i=0;i<6*16;i++) q.A[0][(k*6)*16+i]+=rand()%5000-2500; else for(int i=0;i<16*w;i++) q.P[0][k*16*w+i]+=rand()%5000-2500;
  I*b=plane(&q,0,&h,&w); printf(what?"HP of band 5 changed; rows changed per band:":"DC and LP of band 5 changed; rows changed per band:");
  for(int bb=0;bb<10;bb++){ int r=0; for(int y=0;y<16;y++) r+=memcmp(a+(16*bb+y)*w,b+(16*bb+y)*w,8*w)!=0; printf(" %d",r);} puts(""); memcpy(q.A[0],sA,n*64); memcpy(q.P[0],sP,n*1024);} }
