/* Unusual paths: slashes behind names, links to files and folders, `.` and `..`, long names and long ways. */
#define _GNU_SOURCE
#include <stdio.h>
#include <fcntl.h>
#include <errno.h>
#include <string.h>
#include <unistd.h>
#include <sys/stat.h>
#include <sys/types.h>
#define P(x) do{errno=0;long r=(x);printf("%s = %ld %d\n",#x,r<0?r:0,r<0?errno:0);}while(0)
int main(){ struct stat s; close(creat("f",0644)); mkdir("d",0755); mkdir("d/e",0755); symlink("f","lf"); symlink("d","ld"); symlink("lf/","lfs"); symlink("d/","lds"); symlink("none","ln");
P(open("lf/",0)); P(open("f/",0)); P(open("lfs",0)); P(open("lds",0)); P(open("ld/",0)); P(stat("lf/",&s)); P(lstat("lf/",&s)); P(lstat("ld/",&s)); printf("%o\n",s.st_mode); P(chmod("lf/",0600)); P(truncate("lf/",0)); P(access("lf/",0)); P(open("new/",O_CREAT|O_RDWR,0644)); P(open("ln/",O_CREAT|O_RDWR,0644)); P(utimensat(AT_FDCWD,"lf/",0,0)); P(link("lf/","x1")); P(readlink("lf/",(char[9]){0},9)); P(readlink("ld/",(char[9]){0},9));
P(rename("f/","g")); P(rename("lf/","g")); P(rename("ld/","g")); P(rename("d","g/")); P(rename("g","d")); P(rename("f","g/")); P(rename(".","o")); P(rename("d/.","o")); P(rename("d/..","o")); P(rename("f",".")); P(rename("d","d/e")); P(rename("d/e","d")); P(rmdir(".")); P(rmdir("d/.")); P(rmdir("d/..")); P(rmdir("ld/")); P(unlink("lf/")); P(unlink("ld/")); P(unlink("d/")); P(unlink(".")); P(mkdir("ln/",0755)); P(mkdir("lf/",0755)); P(mkdir("n/",0755)); P(symlink("a","sy/")); P(mkdir(".",0755)); P(rename("n/","n2/")); P(unlink("none")); P(rmdir("none"));
char big[300]; memset(big,'a',255); big[255]=0; P(mkdir(big,0755)); big[255]='a'; big[256]=0; P(mkdir(big,0755)); char l[5000]; memset(l,'/',4096); l[4096]=0; P(open(l,0)); l[4095]=0; P(open(l,0)); }
