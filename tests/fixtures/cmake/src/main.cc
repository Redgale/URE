#include "area.h"
#include "config.h"
#include <cstdlib>
#include <iostream>
#include <stdexcept>
#include <thread>
extern "C" { extern int corners_asked; int corners(); }
#if !defined HAVE_GETADDRINFO || !defined HAVE_FILESYSTEM || defined HAVE_NO_SUCH_FUNCTION
#error "what configure found is wrong"
#endif
int main(int n, char **v) {
  if (n < 2) return 2;
  int side = std::atoi(v[1]), a = 0;
  try { std::cout << (packed(side) < 100) << '\n'; } catch (const std::out_of_range &e) { std::cout << "out of range: " << e.what() << '\n'; return 1; }
  std::thread([&] { a = area(side); }).join();
  std::cout << "shapes " VERSION " on " SYSTEM ": area " << a << ", corners " << corners() << " asked " << corners_asked << '\n';
}
