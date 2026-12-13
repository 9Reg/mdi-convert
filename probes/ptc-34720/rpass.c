// Render track 2: annealing search of the rounding modes and granularities of the four 1-D passes on rcases.py's csB.bin. build: cc -O3 -o rpass rpass.c; run beside out/:
// rpass <class bits> <header> <|t| limit> <seconds> <controls> <share 0 none 1 levels 2 all 3 passes>
#include "rpass.h"
#include <math.h>
#include <time.h>
static int CM=3,HD=314678; static double TM=1.3; static int sel(const K*k){return ((CM>>k->cls)&1)&&(HD==0||k->hdr==HD)&&abs(k->t)<TM*1000;}
static int TL=100; static pthread_mutex_t mu=PTHREAD_MUTEX_INITIALIZER; static int seedc=1; static double PEN=.15; static int SH=0;
static P best[8000]; static double bs[8000]; static int nb;
static int cnt(P*p,int lim){int s=0; for(int i=0;i<nk&&s<=lim;i++)s+=evalp(&ks[i],p,0)!=ks[i].up;return s;}
static uint32_t rn(uint64_t*s){*s=*s*6364136223846793005ULL+1442695040888963407ULL;return *s>>33;}
static double pen(P*p){int c=0;for(int i=0;i<4;i++)for(int j=0;j<NOP;j++)c+=p->p[i].o[j].m!=0;return c*PEN;}
static void mut(P*p,uint64_t*s){ int r=rn(s)%25; if(r==0){p->hf[rn(s)&1]^=1;return;} int i=rn(s)&3,j=rn(s)%NOP; O1 v; v.m=rn(s)%6; if(rn(s)%3==0)v.m=0; v.g=v.m?(int)(rn(s)%4)-2:0; p->p[i].o[j]=v; if(SH==1){p->p[i^2].o[j]=v;} if(SH==2)for(int q=0;q<4;q++)p->p[q].o[j]=v; if(SH==3){p->p[i^1].o[j]=v;} }
static void*w(void*a){ time_t t0=time(0); while(time(0)-t0<TL){ pthread_mutex_lock(&mu);uint64_t s=seedc++*7919ULL+12345;pthread_mutex_unlock(&mu); for(int i=0;i<10;i++)rn(&s);
 P p; memset(&p,0,sizeof p); p.hf[0]=rn(&s)&1;p.hf[1]=rn(&s)&1; int n=rn(&s)%30; for(int i=0;i<n;i++)mut(&p,&s); double cur=cnt(&p,1<<30)+pen(&p); P bp=p;double bb=cur;
 for(double T=5;T>.12&&time(0)-t0<TL;T*=.998){ P q=p; mut(&q,&s); if(rn(&s)%2)mut(&q,&s); if(!memcmp(&p,&q,sizeof p))continue; double u=(rn(&s)%1000000+1)/1e6; double lim=cur-T*log(u); double pp=pen(&q); int v=cnt(&q,(int)(lim-pp)+1); if(v+pp<=lim){p=q;cur=v+pp;if(cur<bb){bb=cur;bp=q;}} }
 pthread_mutex_lock(&mu); if(nb<8000){best[nb]=bp;bs[nb++]=bb;} pthread_mutex_unlock(&mu);} return 0;}
static const char*nm[]={"Z1","Z2","PX","S5","X1","X2","X3","HA","HB","END"}; static const char*mm="xfcntd";
static void pr(P*p){ for(int i=0;i<4;i++){printf("\n     %s%d %s:",i<2?"L2":"L1",i%2+1,(p->hf[i/2]^(i%2))?"h":"v"); for(int j=0;j<NOP;j++)if(p->p[i].o[j].m)printf(" %s=%c%+d",nm[j],mm[(int)p->p[i].o[j].m],p->p[i].o[j].g);} printf("\n"); }
static int key(const K*k){return !k->bad;} static int kc(const void*a,const void*b){return key(a)-key(b);}
int main(int ac,char**av){ CM=atoi(av[1]);HD=atoi(av[2]);TM=atof(av[3]);TL=atoi(av[4]); int good=atoi(av[5]); SH=atoi(av[6]); int top=ac>7?atoi(av[7]):6; loadk("out/csB.bin",sel); qsort(ks,nk,sizeof(K),kc); int b=0;while(b<nk&&ks[b].bad)b++; 
 int keep=b; uint64_t s=5; int gl=nk-b; for(int i=b;i<nk;i++) if((int)(rn(&s)%gl)<good) ks[keep++]=ks[i]; nk=keep; fprintf(stderr,"cases %d bad %d\n",nk,b);
 pthread_t th[9]; for(int i=0;i<9;i++)pthread_create(&th[i],0,w,0); for(int i=0;i<9;i++)pthread_join(th[i],0);
 printf("restarts %d\n",nb); for(int k=0;k<top;k++){int m=-1;for(int i=0;i<nb;i++)if(bs[i]>=0&&(m<0||bs[i]<bs[m]))m=i; if(m<0)break; printf("%.2f wrong %d",bs[m],cnt(&best[m],1<<30));pr(&best[m]);bs[m]=-1;} }
