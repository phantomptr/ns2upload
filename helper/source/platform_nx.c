/* AVA1's platform layer for the Switch 2 (ava1_platform.h says what each function promises). */
#include "ava1_platform.h"

#include <errno.h>
#include <stdio.h>
#include <switch.h>
#include <unistd.h>

int ava1_platform_random(uint8_t *buf, size_t n) {
    Result rc = csrngInitialize();
    if (R_SUCCEEDED(rc)) {
        rc = csrngGetRandomBytes(buf, n);
        csrngExit();
    }
    return R_SUCCEEDED(rc) ? 0 : -1; /* keys come from this: no weaker fallback */
}

void ava1_platform_sleep_ms(unsigned ms) { svcSleepThread((s64)ms * 1000000); }

int ava1_platform_preallocate(int fd, uint64_t len, const char **how) {
    *how = "ftruncate"; /* fsFileSetSize: reserves the clusters */
    return ftruncate(fd, (off_t)len) == 0 ? 0 : errno;
}

void ava1_platform_fs_type(int fd, char *out, size_t cap) {
    (void)fd;
    if (cap) snprintf(out, cap, "sdmc");
}

int ava1_platform_reopen_after_prealloc(int fd) {
    (void)fd;
    return 0;
}

void ava1_platform_set_mtime(int fd, const char *path, uint64_t mtime) {
    (void)fd; /* the filesystem service has no call to set a file's time */
    (void)path;
    (void)mtime;
}

int ava1_platform_drop_cache(int fd, uint64_t off, uint64_t len, const char **how) {
    (void)fd;
    (void)off;
    (void)len;
    *how = "no call to drop cached pages on this console";
    return ENOTSUP;
}

int ava1_platform_open_direct(const char *path) {
    (void)path;
    errno = ENOTSUP;
    return -1;
}
