/* Flang's code for x86-64 passes a complex number as two numbers; C for WebAssembly passes its address. fc sends Fortran's calls here. */
#include <complex.h>
#define ONE(n) double _Complex ure_fortran_##n(double re, double im) { return n(CMPLX(re, im)); }
ONE(csqrt) ONE(cexp) ONE(clog) ONE(csin) ONE(ccos)
double ure_fortran_cabs(double re, double im) { return cabs(CMPLX(re, im)); }
