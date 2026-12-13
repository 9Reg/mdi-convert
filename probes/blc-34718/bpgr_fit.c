#define LIB
#include "bpgr.c"
#include "truth.h"
int main(){ setvbuf(stdout,0,_IOLBF,0); int best=-999; long cnt=0; int use[4]={3,7,11,2}, tr[4]={1,3,5,0};
 for(int LL=4;LL<=8;LL*=2)for(kp0=2*LL;kp0<=4*LL;kp0+=LL/4)for(int up=0;up<=2*LL;up++)for(int dn=0;dn<=4*LL;dn++)for(int q=0;q<3;q++)for(reset=0;reset<2;reset++)for(sg=0;sg<2;sg++)for(ord=0;ord<3;ord++)for(K0=0;K0<2;K0++)for(int kk=4;kk<10;kk+=2){
  L=LL;Up=up;Dn=dn;Uq=q==0?Up:q==1?(Up+1)/2:L; km=kk*L; int sc=0;
  for(int u=0;u<4;u++){ int s=use[u]; stopb=SB[s]-2; dec(s); int*t=TT[tr[u]]; for(int i=0;i<SN[s];i++){ if(t[i]==99999)continue; int a=abs(t[i])>>stopb,b=val[i]>>stopb; if(a==b)sc+=a!=0; else sc-=1; } if(u==1&&sc<best-60)break; }
  if(sc>best){best=sc;cnt=0;} if(sc==best&&cnt++<6)printf("%d L%d kp0 %d Up %d Dn %d Uq %d reset %d sg %d ord %d K0 %d km %d\n",sc,L,kp0,Up,Dn,Uq,reset,sg,ord,K0,kk);
 } printf("%ld\n",cnt); }
