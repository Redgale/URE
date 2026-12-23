#ifndef LIBSHA1_H
#define LIBSHA1_H
#include <stdint.h>
typedef struct { uint32_t h[5]; uint64_t length; uint8_t rest[64]; } sha1_ctx;
void sha1_begin(sha1_ctx *);
void sha1_hash(const unsigned char *, unsigned long, sha1_ctx *);
void sha1_end(unsigned char *, sha1_ctx *);
#endif
