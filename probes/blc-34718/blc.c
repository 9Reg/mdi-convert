// Code 34718 probe decoder, judged on the key. usage: blc <page>.raw PERCTX=1 QI=-1 VERB=3 (README.md). DUMP=<file> in the environment writes the decoded page
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef unsigned char u8;
static u8 *d,*key,*im; static unsigned W,H,len; static long pos;
static int bit(void){ long p=pos++; return p<(long)len*8 ? (d[p>>3]>>(7-(p&7)))&1 : 0; }
/* options */
static int NT=2,OUT=0,   /* outside value: 0 white 1 black 2 = left-outside takes row's first-pixel flag */
 PERCTX=1, QI=-1, QMAX=7, K0=1, G=16, KMAX=14, RESET=0,RRUN=1, X0=0, QT=4, VERB=1, DNSET=0, MAXB=100000, KCAP=1, QUPD=0,CAP=224,PADF=1;
static int Up[6]={3,3,4,5,6,8}, Dn[7]={0,3,6,6,8,10,12};
static int q[4096],kp[4096],runc[4096],st[4096]; static u8 *fl;
/* rows are padded on the right to PM pixels: PV 0 = copies of the row's last pixel, 1 white, 2 black, 3 the predictor's guess, 4 the pixel two to the left;
   PQ: the pads update the predictors (no counter, no bit of the stream) */
static int PM=8,PV=0,PQ=1; static unsigned P;
static int fx(int y,int x){ /* pixel with outside rule, y may be <0 */
  if(y<0) return OUT==1;
  if(x<0) return OUT==2? fl[y]: OUT==3? im[(long)y*P] : OUT==1;
  if(x>=(int)P) return OUT==3? im[(long)y*P+P-1] : OUT==1;
  return im[(long)y*P+x]; }
static int ctx(int y,int x){ int C=0; for(int t=-1;t<=1;t++)C=C<<1|fx(y-2,x+t); for(int t=-2;t<=2;t++)C=C<<1|fx(y-1,x+t); for(int t=-NT;t<=-1;t++)C=C<<1|fx(y,x+t); return C; }
static void upd(int C,int up){ if(up){if(q[C]>0)q[C]--;}else if(q[C]<QMAX)q[C]++; }
int main(int c,char**v){
  FILE*f=fopen(v[1],"rb"); unsigned h[3]; fread(h,4,3,f); W=h[0];H=h[1];len=h[2]; d=malloc(len);fread(d,1,len,f); key=malloc((long)W*H);fread(key,1,(long)W*H,f);
  for(int i=2;i<c;i++){ char n[32]; int x; if(sscanf(v[i],"%31[^=]=%d",n,&x)==2){
   #define O(a) if(!strcmp(n,#a)) a=x;
   O(NT)O(PM)O(PV)O(PQ)O(OUT)O(PERCTX)O(QI)O(QMAX)O(K0)O(G)O(KMAX)O(RESET)O(RRUN)O(X0)O(QT)O(VERB)O(MAXB)O(QUPD)O(CAP)O(PADF)
   for(int j=0;j<6;j++){char t[8];sprintf(t,"U%d",j);if(!strcmp(n,t))Up[j]=x;}
   for(int j=0;j<7;j++){char t[8];sprintf(t,"D%d",j);if(!strcmp(n,t))Dn[j]=x;} } }
  P=(W+PM-1)/PM*PM; im=calloc((long)P*H,1); fl=calloc(H+60,1);
  for(int i=0;i<4096;i++){static int T[]={7,7,6,5,5,4,3,3,2,1,0,0,0};q[i]=QI<0?T[__builtin_popcount(i)]:QI;kp[i]=K0*G;runc[i]=-1;}
  pos=40*8; long badpx=0; int badb=0,nb=(H+59)/60,first=-1,modes[4]={0};
  for(int b=0;b<nb&&b<MAXB;b++){
    long p0=pos; int y0=b*60,n=H-y0<60?H-y0:60; int m=bit(); m=m<<1|bit(); modes[m]++;
    u8 uni[60]={0};
    if(m>=2){ int w=bit(); pos=(pos+7)/8*8; for(int y=y0;y<y0+n;y++){fl[y]=!w; memset(im+(long)y*P,!w,P);} }
    else {
      if(m==1){ int nf=PADF?60:n; for(int r=nf-1;r>=0;r--)uni[r]=bit(); for(int r=nf-1;r>=0;r--)fl[y0+r]=!bit(); }
      if(RESET) for(int i=0;i<4096;i++){q[i]=QI;kp[i]=K0*G;}
      if(RRUN)for(int i=0;i<4096;i++)runc[i]=-1;
      int run=0,cx=0,err=0,active=0; 
      for(int r=0;r<n;r++){ int y=y0+r; u8*p=im+(long)y*P;
        if(uni[r]){memset(p,fl[y],P);continue;}
        for(int x=0;x<(int)W;x++){
          if(x==0&&X0==1&&m==1){p[0]=fl[y];continue;}
          int C=ctx(y,x);
          int e=0;
          if(PERCTX){
            if(runc[C]<0){ int k=kp[C]/G; if(!bit()){st[C]=0;runc[C]=1<<k;kp[C]+=Up[k>5?5:k];if(kp[C]>CAP)kp[C]=CAP;}
              else{int rr=0;for(int j=0;j<k;j++)rr=rr<<1|bit();st[C]=1;runc[C]=rr;kp[C]-=Dn[k>6?6:k];if(kp[C]<0)kp[C]=0;} }
            if(st[C]){ if(runc[C]==0){e=1;runc[C]=-1;} else runc[C]--; }
            else { if(--runc[C]==0)runc[C]=-1; }
          } else {
            if(!active){ cx=C; int k=kp[C]/G; if(!bit()){err=0;run=1<<k;kp[C]+=Up[k>5?5:k];if(kp[C]>CAP)kp[C]=CAP;}
              else{int rr=0;for(int j=0;j<k;j++)rr=rr<<1|bit();err=1;run=rr;kp[C]-=Dn[k>6?6:k];if(kp[C]<0)kp[C]=0;} active=1; }
            if(err){ if(run==0){e=1;active=0;} else run--; }
            else if(--run==0)active=0;
          }
          int pr=q[C]>=QT?0:1; int val=pr^e;
          if(x==0&&X0==2&&m==1)val=fl[y];
          p[x]=val;
          upd(C,QUPD?pr:val);
        }
        for(int x=W;x<(int)P;x++){ int C=ctx(y,x); p[x]=PV==0?p[W-1]:PV==1?0:PV==2?1:PV==3?q[C]<QT:p[x-2]; if(PQ)upd(C,p[x]); }
      }
      pos=(pos+7)/8*8;
    }
    long bad=0,fb=-1; for(long y=y0;y<y0+n;y++)for(unsigned x=0;x<W;x++) if(im[y*P+x]!=key[y*W+x]){ if(fb<0)fb=(y-y0)*W+x; bad++; }
    badpx+=bad; if(bad){badb++; if(first<0){first=b; if(VERB)printf("band %d mode %d first bad row %ld col %ld bad %ld  consumed %ld bytes\n",b,m,fb/W,fb%W,bad,(pos-p0)/8);}}
    if(VERB>1)printf("b%d m%d bytes %ld-%ld bad %ld\n",b,m,p0/8,pos/8,bad);
    if(bad&&VERB<3)break;
  }
  if(getenv("DUMP")){FILE*g=fopen(getenv("DUMP"),"wb");for(unsigned y=0;y<H;y++)fwrite(im+(long)y*P,1,W,g);fclose(g);}
  printf("%s OUT%d PER%d X0%d QI%d QM%d: first bad band %d, end %ld of %u, modes %d %d %d %d\n",strrchr(v[1],'/')+1,OUT,PERCTX,X0,QI,QMAX,first,pos/8,len,modes[0],modes[1],modes[2],modes[3]);
}
