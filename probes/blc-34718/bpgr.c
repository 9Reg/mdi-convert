#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include "streams.h"
static int L,Up,Dn,Uq,kp0,reset,sg,ord,K0,km,fl;
static int stopb=0;
static int val[1000],sgv[1000],bad,ovr; static int used;
static unsigned char*d;static int nb,pos;
static inline int bit(){ if(pos>=nb){ovr++;pos++;return 0;} int b=d[pos>>3]>>(7-(pos&7))&1; pos++; return b;}
int dec(int s){ int B=SB[s],n=SN[s]; d=SD[s];nb=SL[s]*8;pos=0;bad=ovr=0; memset(val,0,sizeof val); int kp=kp0;
 for(int b=B-1;b>=stopb;b--){ if(reset==1)kp=kp0;
  char was[1000]; for(int i=0;i<n;i++)was[i]=val[i]!=0;
  if(ord==1)for(int i=0;i<n;i++)if(was[i])val[i]|=bit()<<b;
  int st=0,run=0,one=0,s_=0;
  for(int i=0;i<n;i++){ if(was[i]){ if(ord==2)val[i]|=bit()<<b; continue; }
   if(!st){ int k=kp/L; if(!bit()){one=0;run=1<<k;kp+=k?Up:Uq;if(kp>km)kp=km;} else {run=0;for(int j=0;j<k;j++)run=run*2+bit();one=1;s_=sg?bit():0; if(K0==0||k)kp-=Dn; if(kp<fl)kp=fl;} st=1; }
   if(one){ if(run==0){val[i]=1<<b;sgv[i]=s_;st=0;} else run--; } else if(--run==0)st=0;
   if(ovr>64)return -1;
  }
  if(st&&one)bad++;
  if(ord==0)for(int i=0;i<n;i++)if(was[i])val[i]|=bit()<<b;
 }
 return nb-pos; }
#ifndef LIB
int main(){ for(L=4;L<=16;L*=2)for(kp0=L;kp0<=3*L;kp0+=L/4)for(Up=L/4;Up<=2*L;Up++)for(Dn=L/4;Dn<=3*L;Dn++)for(int q=0;q<4;q++)for(reset=0;reset<2;reset++)for(sg=0;sg<2;sg++)for(ord=0;ord<3;ord++)for(K0=0;K0<2;K0++)for(int kk=0;kk<4;kk++){
  Uq=q==0?Up:q==1?L/4:q==2?L/2:(L*3)/4; km=kk==0?100*L:(kk+3)*L; int sc=0,tb=0; for(int s=0;s<12;s++){ int r=dec(s); if(r>=0&&r<16&&!bad)sc++; tb+=bad; }
  if(sc>=5)printf("%d %d L%d kp0 %d Up %d Dn %d Uq %d reset %d sg %d ord %d K0 %d km %d\n",sc,tb,L,kp0,Up,Dn,Uq,reset,sg,ord,K0,km);
 } return 0; }
#endif
