/* SHA-1 (RFC 3174) with the functions of libsha1, by which the X server recognises equal glyphs. */
#include "libsha1.h"
#include <string.h>

static uint32_t left(uint32_t x, int n) { return x << n | x >> (32 - n); }
static void block(uint32_t h[5], const uint8_t *p)
{
    uint32_t w[80], a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
    for (int i = 0; i < 16; i++) w[i] = (uint32_t) p[4 * i] << 24 | p[4 * i + 1] << 16 | p[4 * i + 2] << 8 | p[4 * i + 3];
    for (int i = 16; i < 80; i++) w[i] = left(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
    for (int i = 0; i < 80; i++) {
        uint32_t f = i < 20 ? (b & c) | (~b & d) : i < 40 || i >= 60 ? b ^ c ^ d : (b & c) | (b & d) | (c & d);
        static const uint32_t k[4] = { 0x5a827999, 0x6ed9eba1, 0x8f1bbcdc, 0xca62c1d6 };
        uint32_t t = left(a, 5) + f + e + k[i / 20] + w[i];
        e = d, d = c, c = left(b, 30), b = a, a = t;
    }
    h[0] += a, h[1] += b, h[2] += c, h[3] += d, h[4] += e;
}
void sha1_begin(sha1_ctx *c) { *c = (sha1_ctx) { .h = { 0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0 } }; }
void sha1_hash(const unsigned char *p, unsigned long n, sha1_ctx *c)
{
    for (; n--; p++) {
        c->rest[c->length++ % 64] = *p;
        if (c->length % 64 == 0) block(c->h, c->rest);
    }
}
void sha1_end(unsigned char *out, sha1_ctx *c)
{
    uint64_t bits = c->length * 8;
    sha1_hash((const unsigned char[]) { 0x80 }, 1, c);
    while (c->length % 64 != 56) sha1_hash((const unsigned char[]) { 0 }, 1, c);
    for (int i = 56; i >= 0; i -= 8) sha1_hash((const unsigned char[]) { bits >> i }, 1, c);
    for (int i = 0; i < 20; i++) out[i] = c->h[i / 4] >> (24 - 8 * (i % 4));
}
