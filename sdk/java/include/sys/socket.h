#include_next <sys/socket.h>
#ifndef AF_PACKET
#define AF_PACKET 17
#endif
#ifndef SOCK_RAW
#define SOCK_RAW 3
#endif
#ifndef SOL_RAW
#define SOL_RAW 255
#endif
#ifndef MSG_OOB
#define MSG_OOB 1
#endif
