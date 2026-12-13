// Which contexts the pixels at a row's right edge can have, judged by the key: from row Y, every bit of a context that looks at x >= XF is free;
// a path dies at a pixel the key contradicts (key black, decode white at even x and y is allowed: the converter's dither). Prints the paths that reach x = XF
// of a later row. usage: edge <page>.raw Y 0 XF 0   (its decoder is the one before step 5's padding rule)
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef unsigned char u8;
static u8 *d,*key,*im; static unsigned W,H,len; static long pos;
static int bit(void){ long p=pos++; return p<(long)len*8 ? (d[p>>3]>>(7-(p&7)))&1 : 0; }
static int Up[6]={3,3,4,5,6,8}, Dn[7]={0,3,6,6,8,10,12};
static int q[1024],kp[1024],runc[1024],st[1024];
static int fx(int y,int x){ return (y<0||x<0||x>=(int)W)?0:im[(long)y*W+x]; }

static int CX(int y,int x){int C=0; for(int t=-1;t<=1;t++)C=C<<1|fx(y-2,x+t); for(int t=-2;t<=2;t++)C=C<<1|fx(y-1,x+t); for(int t=-2;t<=-1;t++)C=C<<1|fx(y,x+t);return C;}
static int pc(int C){int e=0;
 if(runc[C]<0){int k=kp[C]/16; if(!bit()){st[C]=0;runc[C]=1<<k;kp[C]+=Up[k>5?5:k];if(kp[C]>224)kp[C]=224;} else{int rr=0;for(int j=0;j<k;j++)rr=rr<<1|bit();st[C]=1;runc[C]=rr;kp[C]-=Dn[k>6?6:k];if(kp[C]<0)kp[C]=0;}}
 if(st[C]){if(runc[C]==0){e=1;runc[C]=-1;}else runc[C]--;} else if(--runc[C]==0)runc[C]=-1;
 int val=(q[C]<4)^e; if(val){if(q[C]>0)q[C]--;}else if(q[C]<7)q[C]++; return val;}
static int px(int y,int x){return pc(CX(y,x));}
static int XF,Y,EXTRA; static u8 un[60]; static int Y0; static long best=-1; static int tr[100],ch[100],n;
static int bad(int y,int x,int val){int kk=key[(long)y*W+x]; return val!=kk&&!(kk&&!val&&!(x&1)&&!(y&1));}
static void go(int y,int x){
  for(;;){
    if(y>=Y0+60) return;
    if(un[y-Y0]){y++;x=0;continue;}
    long at=(long)y*W+x;
    if(x==(int)XF&&y>=Y+1){ if(at>best)best=at; if(1){printf("reach %d,%d :",y,x);for(int i=0;i<n;i++)printf(" [%d %d %03x->%03x]",tr[i]/10000,tr[i]%10000,ch[i]>>10,ch[i]&1023);puts("");} }
    if(x>=XF){
      int C=CX(y,x),m=0; for(int t=-1;t<=1;t++)m=m<<1|(x+t>=XF); for(int t=-2;t<=2;t++)m=m<<1|(x+t>=XF); for(int t=-2;t<=-1;t++)m=m<<1|(x+t>=XF);
      int sq[1024],sk[1024],sr[1024],ss[1024]; memcpy(sq,q,sizeof q);memcpy(sk,kp,sizeof q);memcpy(sr,runc,sizeof q);memcpy(ss,st,sizeof q); long sp=pos;
      for(int sub=m;;sub=(sub-1)&m){ int D=(C&~m)|((C&m)^ (m^sub)); int val=pc(D); if(!bad(y,x,val)){ im[(long)y*W+x]=val; tr[n]=y*10000+x;ch[n]=C<<10|D;n++; int ny=y,nx=x+1; if(nx>=(int)W){ny++;nx=0;} go(ny,nx); n--; }
        memcpy(q,sq,sizeof q);memcpy(kp,sk,sizeof q);memcpy(runc,sr,sizeof q);memcpy(st,ss,sizeof q);pos=sp; if(!sub)break;}
      return; }
    int val=px(y,x); if(bad(y,x,val))return; im[(long)y*W+x]=val;
    if(++x>=(int)W){x=0;y++;}
  } }
int main(int c,char**v){
 FILE*f=fopen(v[1],"rb"); unsigned h[3]; fread(h,4,3,f); W=h[0];H=h[1];len=h[2]; d=malloc(len);fread(d,1,len,f); key=malloc((long)W*H);fread(key,1,(long)W*H,f); im=calloc((long)W*H,1);
 Y=atoi(v[2]);int X0=atoi(v[3]),X1=atoi(v[4]),thr=atoi(v[5]);
 static int T[]={7,7,6,5,5,4,3,3,2,1,0}; for(int i=0;i<1024;i++){q[i]=T[__builtin_popcount(i)];kp[i]=16;runc[i]=-1;}
 pos=320; static u8 uni[60],fl[60];
 for(int b=0;;b++){ int y0=b*60,m=bit();m=m<<1|bit(); if(m>=2){pos=(pos+7)/8*8;continue;} memset(uni,0,60);
  if(m==1){for(int r=59;r>=0;r--)uni[r]=bit();for(int r=59;r>=0;r--)fl[r]=!bit();}
  for(int i=0;i<1024;i++)runc[i]=-1;
  for(int r=0;r<60;r++){int y=y0+r; if(uni[r]){memset(im+(long)y*W,fl[r],W);continue;}
   for(int x=0;x<W;x++){
    if(y==Y&&x==X0){memcpy(un,uni,60);Y0=y0;XF=X1;go(y,x);return 0;}
    im[(long)y*W+x]=px(y,x);
    if(y==Y&&x>=X1)return 0;
   }}
  pos=(pos+7)/8*8; } }
