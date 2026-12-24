/* Force-included into AVA1's C sources: declarations newlib lacks on the Switch. The functions are in
 * nx_posix.c. AVA1 itself stays unmodified (third_party/ava1, pinned to a tag). */
#ifndef NX_COMPAT_H
#define NX_COMPAT_H

#include <sys/types.h>
#include <sys/resource.h>

#if !defined(RLIMIT_NOFILE) && !defined(__linux__)
#define NX_OWN_RLIMIT
typedef unsigned long long rlim_t;
struct rlimit {
    rlim_t rlim_cur, rlim_max;
};
#define RLIMIT_NOFILE 7
#define RLIM_INFINITY (~0ULL)
int getrlimit(int what, struct rlimit *out);
int setrlimit(int what, const struct rlimit *in);
#endif

#endif
