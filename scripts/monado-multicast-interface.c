#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <sys/socket.h>

/* Monado Phone joins its multicast group on INADDR_ANY. With a Tailscale
 * exit node, Linux may choose tailscale0 instead of the local Wi-Fi device. */
int setsockopt(int fd, int level, int option, const void *value, socklen_t size) {
    static int (*real_setsockopt)(int, int, int, const void *, socklen_t);
    if (!real_setsockopt) {
        real_setsockopt = dlsym(RTLD_NEXT, "setsockopt");
    }

    const char *address = getenv("MONADO_MULTICAST_INTERFACE");
    if (address && level == IPPROTO_IP && option == IP_ADD_MEMBERSHIP &&
        size == sizeof(struct ip_mreq)) {
        struct ip_mreq request = *(const struct ip_mreq *)value;
        if (request.imr_interface.s_addr == htonl(INADDR_ANY) &&
            request.imr_multiaddr.s_addr == inet_addr("239.1.1.1") &&
            inet_pton(AF_INET, address, &request.imr_interface) == 1) {
            return real_setsockopt(fd, level, option, &request, sizeof(request));
        }
    }
    return real_setsockopt(fd, level, option, value, size);
}
