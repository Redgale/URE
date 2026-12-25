#include <stdio.h>
int main(void) {
  printf("static const int squares[] = {");
  for (int i = 0; i < 10; i++) printf("%d,", i * i);
  puts("};");
}
