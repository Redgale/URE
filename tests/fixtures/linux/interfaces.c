/* The network interfaces that a program finds, and datagrams by path. Of the interfaces only `lo`, which every Linux has. */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netpacket/packet.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

static const char *show(struct sockaddr *a) {
  static char text[2][INET6_ADDRSTRLEN]; static int turn; char *t = text[turn ^= 1];
  if (!a) return "none";
  if (a->sa_family == AF_INET) return inet_ntop(AF_INET, &((struct sockaddr_in *)a)->sin_addr, t, sizeof text[0]);
  if (a->sa_family == AF_INET6) return inet_ntop(AF_INET6, &((struct sockaddr_in6 *)a)->sin6_addr, t, sizeof text[0]);
  return "other";
}
static struct sockaddr_un at(const char *path) { struct sockaddr_un a = {.sun_family = AF_UNIX}; strcpy(a.sun_path, path); return a; }

int main(void) {
  struct ifaddrs *all;
  if (getifaddrs(&all)) { perror("getifaddrs"); return 1; }
  for (int family = AF_INET; family; family = family == AF_INET ? AF_INET6 : family == AF_INET6 ? AF_PACKET : 0)
    for (struct ifaddrs *i = all; i; i = i->ifa_next) {
      if (strcmp(i->ifa_name, "lo") || !i->ifa_addr || i->ifa_addr->sa_family != family) continue;
      printf("lo family %d flags %x", family, i->ifa_flags & 0xffff);
      if (family == AF_PACKET) { struct sockaddr_ll *l = (void *)i->ifa_addr; printf(" index %d type %d address %d bytes\n", l->sll_ifindex, l->sll_hatype, l->sll_halen); }
      else printf(" %s mask %s\n", show(i->ifa_addr), show(i->ifa_netmask));
    }
  freeifaddrs(all);
  char name[IF_NAMESIZE]; int found = 0;
  unsigned index = if_nametoindex("lo"); char *back = if_indextoname(1, name); unsigned none = if_nametoindex("nosuch0"); printf("index %u, name %s, none %u %s\n", index, back ? back : "?", none, strerror(errno));
  struct if_nameindex *n = if_nameindex(); for (int i = 0; n && n[i].if_index; i++) found += !strcmp(n[i].if_name, "lo") && n[i].if_index == 1; if_freenameindex(n); printf("listed %d\n", found);
  int s = socket(AF_INET, SOCK_DGRAM, 0); struct ifreq r = {.ifr_name = "lo"};
  int e = ioctl(s, SIOCGIFFLAGS, &r); printf("flags %d %x\n", e, r.ifr_flags & 0xffff);
  e = ioctl(s, SIOCGIFADDR, &r); printf("address %d %s\n", e, show(&r.ifr_addr)); e = ioctl(s, SIOCGIFNETMASK, &r); printf("mask %d %s\n", e, show(&r.ifr_netmask));
  e = ioctl(s, SIOCGIFMTU, &r); printf("mtu %d %d\n", e, r.ifr_mtu); e = ioctl(s, SIOCGIFHWADDR, &r); printf("hardware %d %d\n", e, r.ifr_hwaddr.sa_family);
  strcpy(r.ifr_name, "nosuch0"); e = ioctl(s, SIOCGIFFLAGS, &r); printf("none %d %s\n", e, strerror(errno));
  struct ifreq list[16]; struct ifconf c = {.ifc_len = sizeof list, .ifc_req = list}; e = ioctl(s, SIOCGIFCONF, &c); found = 0;
  for (int i = 0; i < c.ifc_len / (int)sizeof *list; i++) if (!strcmp(list[i].ifr_name, "lo")) { found++; printf("conf %d %s\n", e, show(&list[i].ifr_addr)); }
  close(s);

  /* Datagrams between sockets with a path, and from one without. */
  struct sockaddr_un a = at("/tmp/ure-a.sock"), b = at("/tmp/ure-b.sock"), from; char text[64]; socklen_t len;
  int x = socket(AF_UNIX, SOCK_DGRAM, 0), y = socket(AF_UNIX, SOCK_DGRAM, 0), z = socket(AF_UNIX, SOCK_DGRAM, 0);
  e = bind(x, (void *)&a, sizeof a); printf("bind %d", e); e = bind(y, (void *)&b, sizeof b); printf(" %d\n", e);
  alarm(20); printf("send %zd\n", sendto(x, "one", 3, 0, (void *)&b, sizeof b)); e = connect(z, (void *)&b, sizeof b); printf("connect %d", e); e = send(z, "second", 6, 0); printf(", send %d\n", e);
  struct pollfd p = {.fd = y, .events = POLLIN}; printf("poll %d\n", poll(&p, 1, 1000));
  for (int i = 0; i < 2; i++) { len = sizeof from; memset(&from, 0, sizeof from); ssize_t k = recvfrom(y, text, sizeof text, 0, (void *)&from, &len); printf("got %.*s from '%s'\n", (int)k, text, len > 2 ? from.sun_path : ""); }
  close(y); unlink("/tmp/ure-b.sock"); e = sendto(x, "x", 1, 0, (void *)&b, sizeof b); printf("gone %d %s\n", e, strerror(errno));
  errno = 0; e = connect(z, (void *)&a, sizeof a); printf("again %d\n", e); close(x); e = send(z, "x", 1, 0); printf("closed %d %s\n", e, strerror(errno)); unlink("/tmp/ure-a.sock");
  return 0;
}
