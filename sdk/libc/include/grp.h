#ifndef URE_GRP_H
#define URE_GRP_H
#include <sys/types.h>
#ifdef __cplusplus
extern "C" {
#endif
struct group { char *gr_name, *gr_passwd; gid_t gr_gid; char **gr_mem; };
struct group *getgrgid(gid_t);
struct group *getgrnam(const char *);
struct group *getgrent(void);
int getgrgid_r(gid_t, struct group *, char *, size_t, struct group **);
int getgrnam_r(const char *, struct group *, char *, size_t, struct group **);
int getgrouplist(const char *, gid_t, gid_t *, int *);
int initgroups(const char *, gid_t);
void setgrent(void);
void endgrent(void);
#ifdef __cplusplus
}
#endif
#endif
