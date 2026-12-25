#include "area.h"
#include "table.h"
#include <stdexcept>
#include <vector>
#include <zlib.h>
int area(int side) {
  if (side < 0 || side > 9) throw std::out_of_range("side");
  return squares[side];
}
unsigned long packed(int side) {
  std::vector<Bytef> in(area(side) * 100), out(compressBound(in.size()));
  uLongf n = out.size();
  compress(out.data(), &n, in.data(), in.size());
  return n;
}
