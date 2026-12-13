/* Which code tables (bit counts per unary prefix) make packet arrays of tag 0x82.. end right?
   stdin: lines "n hexbytes" = arrays of n values that start at byte 0 (algorithm byte removed) and whose end is followed by
   a byte of class 100xxxxx (next algorithm byte) . usage: bab <lo> <hi> <levels>  Prints tables and the end positions. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static unsigned char d[64][600];static int n[64],L[64],K,T[40],lev,mx;
static int run(int a){long p=0,e=L[a]*8L;for(int i=0;i<n[a];i++){int q=0;while(p<e&&(d[a][p>>3]>>(7-(p&7))&1)){p++;if(++q>lev)return -1;}p++;p+=T[q];if(p>e)return -1;}
 int by=(p+7)/8; /* pads must be zero */ for(long r=p;r<by*8L;r++)if(d[a][r>>3]>>(7-(r&7))&1)return -1; return by;}
static void rec(int k){if(k>lev){for(int a=0;a<K;a++){int e=run(a);if(e<0||e>=L[a])return;if((d[a][e]&0xf8)!=0x80)return;}
  for(int i=0;i<=lev;i++)printf("%d ",T[i]);printf("| ends");for(int a=0;a<K;a++)printf(" %d(%02x)",run(a),d[a][run(a)]);puts("");return;}
 for(int v=T[k-1]>1?T[k-1]:1;v<=mx;v++){T[k]=v;rec(k+1);}}
int main(int c,char**v){mx=atoi(v[1]);lev=atoi(v[2]);char s[2000];while(scanf("%d %1999s",&n[K],s)==2){L[K]=strlen(s)/2;for(int i=0;i<L[K];i++){unsigned x;sscanf(s+2*i,"%2x",&x);d[K][i]=x;}K++;}
 T[0]=0;rec(1);}
