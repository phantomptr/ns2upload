#include "nx_posix.h"
#include "nx_compat.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#define PATH_CAP 1100 /* AVA1_MAX_PATH (1024) and a suffix */
#define ASIDE ".ns2old"
#define RC_LOCKED 0xE02 /* the filesystem's "target locked": the file is open */

int __real_open(const char *path, int flags, ...);
int __real_close(int fd);
int __real_fsync(int fd);
int __real_rename(const char *from, const char *to);
#ifndef __real_stat_nx /* the PC test puts its model of the card here */
int __real_stat(const char *path, struct stat *st);
int __real_lstat(const char *path, struct stat *st);
#define __real_stat_nx __real_stat
#define __real_lstat_nx __real_lstat
#endif

/* ---- pread / pwrite ---------------------------------------------------------------------------
 * newlib has neither. A descriptor's offset is shared, so the seek, the transfer and the seek back are
 * one step under a lock picked by descriptor. */
#define IO_LOCKS 32
static pthread_mutex_t g_io[IO_LOCKS] = {[0 ... IO_LOCKS - 1] = PTHREAD_MUTEX_INITIALIZER};

static ssize_t at(int fd, void *rbuf, const void *wbuf, size_t n, off_t off) {
    pthread_mutex_t *m = &g_io[(unsigned)fd % IO_LOCKS];
    ssize_t k = -1;
    off_t was;
    int err = 0;
    pthread_mutex_lock(m);
    was = lseek(fd, 0, SEEK_CUR);
    if (was < 0 || lseek(fd, off, SEEK_SET) < 0) {
        err = errno;
    } else {
        k = rbuf ? read(fd, rbuf, n) : write(fd, wbuf, n);
        if (k < 0) err = errno;
        (void)lseek(fd, was, SEEK_SET);
    }
    pthread_mutex_unlock(m);
    if (k < 0) errno = err;
    return k;
}

ssize_t pread(int fd, void *buf, size_t n, off_t off) { return at(fd, buf, NULL, n, off); }
ssize_t pwrite(int fd, const void *buf, size_t n, off_t off) { return at(fd, NULL, buf, n, off); }

/* ---- descriptor limit ------------------------------------------------------------------------ */
#ifdef NX_OWN_RLIMIT
int getrlimit(int what, struct rlimit *out) {
    if (what != RLIMIT_NOFILE) {
        errno = EINVAL;
        return -1;
    }
    out->rlim_cur = out->rlim_max = 512; /* AVA1 probes the real ceiling itself */
    return 0;
}
int setrlimit(int what, const struct rlimit *in) {
    (void)what;
    (void)in;
    errno = EPERM;
    return -1;
}
#endif

/* ---- syncing a folder ------------------------------------------------------------------------
 * AVA1 opens a folder and fsyncs it after a rename. Here a folder cannot be opened: opening one gives a
 * stand-in descriptor, and its fsync commits the SD card's filesystem. */
static char g_stand_in[PATH_CAP];

/* Every descriptor opened here: what it is, and for a file its path and flags (replace() needs them).
 * newlib's descriptors stay below 1024. */
#define MAX_FD 1024
static struct {
    char *path; /* NULL: not a file we opened */
    int flags;
    int is_dir;
} g_fd[MAX_FD];
static pthread_mutex_t g_fd_mu = PTHREAD_MUTEX_INITIALIZER;

static void note_fd(int fd, char *path, int flags, int is_dir) {
    char *old;
    if (fd < 0 || fd >= MAX_FD) {
        free(path);
        return;
    }
    pthread_mutex_lock(&g_fd_mu);
    old = g_fd[fd].path;
    g_fd[fd].path = path;
    g_fd[fd].flags = flags;
    g_fd[fd].is_dir = is_dir;
    pthread_mutex_unlock(&g_fd_mu);
    free(old);
}
static int is_dir_fd(int fd) {
    int r;
    if (fd < 0 || fd >= MAX_FD) return 0;
    pthread_mutex_lock(&g_fd_mu);
    r = g_fd[fd].is_dir;
    pthread_mutex_unlock(&g_fd_mu);
    return r;
}
/* The lowest descriptor open on `path` (names ignore case here), or -1. */
static int fd_of(const char *path, int *flags) {
    int i, fd = -1;
    pthread_mutex_lock(&g_fd_mu);
    for (i = 0; i < MAX_FD && fd < 0; i++)
        if (g_fd[i].path && strcasecmp(g_fd[i].path, path) == 0) {
            fd = i;
            *flags = g_fd[i].flags;
        }
    pthread_mutex_unlock(&g_fd_mu);
    return fd;
}

/* ---- stat of an open file ---------------------------------------------------------------------
 * The console's stat opens the file for reading, which fails while it is open for writing: AVA1 would
 * take its own journal for missing. Such a file is open here, so ask that descriptor. */
static int stat_open(const char *path, struct stat *st) {
    int err = errno, flags, fd;
    if (fsdevGetLastResult() == RC_LOCKED && (fd = fd_of(path, &flags)) >= 0 && fstat(fd, st) == 0) return 0;
    errno = err;
    return -1;
}
int __wrap_stat(const char *path, struct stat *st) {
    return __real_stat_nx(path, st) == 0 ? 0 : stat_open(path, st);
}
int __wrap_lstat(const char *path, struct stat *st) {
    return __real_lstat_nx(path, st) == 0 ? 0 : stat_open(path, st);
}

int __wrap_open(const char *path, int flags, int mode) {
    int fd, err;
    struct stat st;
    /* AVA1 opens /dev/null again and again to learn how many files the system allows: count real ones. */
    if (strcmp(path, "/dev/null") == 0 && g_stand_in[0]) return __real_open(g_stand_in, O_RDONLY);
    fd = __real_open(path, flags, mode);
    err = errno;
    if (fd >= 0) {
        note_fd(fd, strdup(path), flags, 0);
        return fd;
    }
    if (fsdevGetLastResult() == RC_LOCKED && err == EIO) {
        /* Open elsewhere (one writer or many readers here): not a broken card, so say what it is. */
        /* Not worth a line for AVA1's look at a live job's journal: it skips the job, as it should. */
        if ((flags & O_ACCMODE) != O_RDONLY) fprintf(stderr, "[sd] %s is in use\n", path);
        err = EBUSY;
    } else if ((flags & O_ACCMODE) == O_RDONLY && !(flags & O_CREAT) && g_stand_in[0] && stat(path, &st) == 0 &&
               S_ISDIR(st.st_mode)) {
        fd = __real_open(g_stand_in, O_RDONLY);
        if (fd >= 0 && fd < MAX_FD) {
            note_fd(fd, NULL, 0, 1);
            return fd;
        }
        if (fd >= 0) __real_close(fd);
        err = EMFILE;
    }
    errno = err;
    return -1;
}

int __wrap_close(int fd) {
    note_fd(fd, NULL, 0, 0); /* before the close: the number may be reused at once */
    return __real_close(fd);
}

int __wrap_fsync(int fd) {
    if (!is_dir_fd(fd)) return __real_fsync(fd);
    if (R_SUCCEEDED(fsdevCommitDevice("sdmc"))) return 0;
    errno = EIO;
    return -1;
}

/* ---- rename over an existing file ------------------------------------------------------------
 * POSIX replaces the target in one step; the console's filesystem refuses. Replacing takes three steps
 * (target aside, new file in place, old one deleted), so an intent file names the target first: after a
 * crash, nx_posix_init finds either the new file in place, or only the old one and puts it back. */
static char g_intent[PATH_CAP];
static pthread_mutex_t g_replace_mu = PTHREAD_MUTEX_INITIALIZER;

static int is_file(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISREG(st.st_mode);
}

static int write_intent(const char *target) {
    size_t n = strlen(target) + 1; /* the NUL ends a complete record */
    int fd = __real_open(g_intent, O_WRONLY | O_CREAT | O_TRUNC, 0600), rc = 0;
    if (fd < 0) return errno;
    if (write(fd, target, n) != (ssize_t)n || __real_fsync(fd) != 0) rc = errno ? errno : EIO;
    if (__real_close(fd) != 0 && rc == 0) rc = errno;
    if (rc != 0) (void)unlink(g_intent);
    return rc;
}

/* An open file cannot be moved, but AVA1 replaces its journal while the old one is open and closes that
 * descriptor afterwards, as POSIX allows. So the descriptor is parked on the stand-in for the exchange;
 * when the exchange fails, unpark opens the old file again under the same number and offset. */
typedef struct {
    int fd, flags;
    off_t at;
} parked_t;

static int park(const char *path, parked_t *p) {
    int s, rc = 0;
    p->fd = fd_of(path, &p->flags);
    if (p->fd < 0) return 0;
    p->at = lseek(p->fd, 0, SEEK_CUR);
    if (__real_fsync(p->fd) != 0) return errno;
    if ((s = __real_open(g_stand_in, O_RDONLY)) < 0) return errno;
    if (dup2(s, p->fd) < 0) rc = errno;
    __real_close(s);
    return rc;
}
static void unpark(const char *path, const parked_t *p) {
    int fd;
    if (p->fd < 0) return;
    fd = __real_open(path, p->flags & ~(O_CREAT | O_EXCL | O_TRUNC));
    if (fd < 0 || dup2(fd, p->fd) < 0) fprintf(stderr, "[sd] cannot open %s again: %s\n", path, strerror(errno));
    else (void)lseek(p->fd, p->at, SEEK_SET);
    if (fd >= 0) __real_close(fd);
}

static int replace(const char *from, const char *to) {
    char aside[PATH_CAP];
    parked_t held;
    int rc;
    if (!g_intent[0]) return EEXIST;
    if (snprintf(aside, sizeof aside, "%s" ASIDE, to) >= (int)sizeof aside) return ENAMETOOLONG;
    if (is_file(aside)) return EEXIST; /* somebody's file, or a replacement nobody finished: keep it */
    if ((rc = write_intent(to)) != 0) return rc;
    if ((rc = park(to, &held)) != 0 || __real_rename(to, aside) != 0) {
        if (rc == 0) rc = errno;
        (void)unlink(g_intent);
        unpark(to, &held);
        return rc;
    }
    if (__real_rename(from, to) != 0) {
        rc = errno;
        if (__real_rename(aside, to) == 0) { /* else the next start puts it back */
            (void)unlink(g_intent);
            unpark(to, &held);
        }
        return rc;
    }
    if (unlink(aside) == 0) (void)unlink(g_intent);
    return 0;
}

static int is_folder(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISDIR(st.st_mode);
}

int __wrap_rename(const char *from, const char *to) {
    int rc;
    if (__real_rename(from, to) == 0) return 0;
    rc = errno;
    /* POSIX also replaces an EMPTY folder (AVA1 holds a new folder's name with one). rmdir refuses a
     * folder with anything in it. A crash in between leaves `from` complete: the resumed job renames it. */
    if (is_folder(from) && is_folder(to)) {
        if (rmdir(to) == 0) return __real_rename(from, to);
        errno = ENOTEMPTY; /* the card says "I/O error", which reads like a broken card */
        return -1;
    }
    if (!is_file(from) || !is_file(to)) {
        errno = rc;
        return -1;
    }
    pthread_mutex_lock(&g_replace_mu);
    rc = replace(from, to);
    pthread_mutex_unlock(&g_replace_mu);
    if (rc == 0) return 0;
    errno = rc;
    return -1;
}

static int finish_replacement(void) {
    char to[PATH_CAP], aside[PATH_CAP];
    int fd = __real_open(g_intent, O_RDONLY);
    ssize_t n;
    if (fd < 0) return errno == ENOENT ? 0 : errno;
    n = read(fd, to, sizeof to);
    __real_close(fd);
    /* A record without its NUL was cut while being written: nothing had moved yet. */
    if (n > 1 && memchr(to, 0, (size_t)n) == to + n - 1 &&
        snprintf(aside, sizeof aside, "%s" ASIDE, to) < (int)sizeof aside && is_file(aside)) {
        if ((is_file(to) ? unlink(aside) : __real_rename(aside, to)) != 0) return errno;
        fprintf(stderr, "[sd] finished an interrupted replacement of %s\n", to);
    }
    return unlink(g_intent) == 0 ? 0 : errno;
}

int nx_posix_init(const char *state_dir) {
    int fd;
    snprintf(g_stand_in, sizeof g_stand_in, "%s/folder", state_dir);
    snprintf(g_intent, sizeof g_intent, "%s/replacing", state_dir);
    fd = __real_open(g_stand_in, O_WRONLY | O_CREAT, 0600);
    if (fd < 0) return errno;
    __real_close(fd);
    return finish_replacement();
}
