#include <math.h>
#include <stdint.h>
/* The product of two floats is exact as a double. The sum is rounded to odd: when it is not exact, its last bit is set. Rounding that
 * to a float gives the same as rounding once. musl's own version asks the processor whether a sum was exact, which WebAssembly cannot
 * tell. */
float fmaf(float x, float y, float z)
{
	double p = (double)x * y, s = p + z;
	double b = s - p, e = (p - (s - b)) + (z - b);
	union { double f; uint64_t i; } u = { s };
	if (isfinite(s) && e != 0 && !(u.i & 1)) {
		if ((e > 0) == (s > 0)) u.i++; else u.i--;
	}
	return u.f;
}
