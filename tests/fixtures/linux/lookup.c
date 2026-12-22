// Prints a name's first address, or why there is none.
#include <arpa/inet.h>
#include <netdb.h>
#include <stdio.h>
#include <sys/socket.h>

int main(int argc, char **argv) {
  struct addrinfo want = {.ai_family = AF_INET, .ai_socktype = SOCK_STREAM}, *got;
  char text[INET_ADDRSTRLEN];
  if (argc != 2) return 2;
  int e = getaddrinfo(argv[1], "80", &want, &got);
  if (e) { printf("%s: %s\n", argv[1], gai_strerror(e)); return 1; }
  printf("%s is %s\n", argv[1], inet_ntop(AF_INET, &((struct sockaddr_in *)got->ai_addr)->sin_addr, text, sizeof text));
  freeaddrinfo(got);
  return 0;
}
