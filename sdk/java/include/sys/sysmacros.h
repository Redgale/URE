#pragma once
#define major(d) ((unsigned)(((d) >> 8) & 0xfff) | (unsigned)(((d) >> 32) & ~0xfffu))
#define minor(d) ((unsigned)((d) & 0xff) | (unsigned)(((d) >> 12) & ~0xffu))
#define makedev(x, y) ((((x) & 0xfffffull) << 8) | (((x) & 0xfffff000ull) << 32) | ((y) & 0xffull) | (((y) & 0xffffff00ull) << 12))
