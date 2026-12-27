/* nx_posix.c on the PC, over a folder that follows the console's rules (measured by helper/probe): rename
 * never replaces, and an open file cannot be moved, deleted or opened again for writing. Every step of a
 * replacement can be made the last one before a "power cut"; the next start must find a whole file. */
#include <assert.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/iosupport.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "nx_posix.h"
#include "policy.h"
#include "switch.h"

int __wrap_open(const char *path, int flags, int mode);
int __wrap_close(int fd);
int __wrap_fsync(int fd);
int __wrap_rename(const char *from, const char *to);

static uint32_t g_last;
static int g_commits;
int __real_stat(const char *p, struct stat *st);
static int g_left = -1; /* changes to the card until the power goes; -1: it stays */
static int g_fail_rename = -1;
#define POWER_CUT 77

Result fsdevCommitDevice(const char *n) { assert(strcmp(n, "sdmc") == 0); g_commits++; return 0; }
Result fsdevGetLastResult(void) { return g_last; }

static void change(void) {
    if (g_left == 0) _exit(POWER_CUT);
    if (g_left > 0) g_left--;
}
static int same(const struct stat *a, const struct stat *b) { return a->st_dev == b->st_dev && a->st_ino == b->st_ino; }
/* How `path` is open in this process: 0 not, 1 for reading, 2 for writing. */
static int open_as(const char *path) {
    struct stat p, f;
    int fd, how = 0;
    if (__real_stat(path, &p) != 0) return 0;
    for (fd = 3; fd < 64; fd++)
        if (fstat(fd, &f) == 0 && same(&p, &f)) {
            int w = (fcntl(fd, F_GETFL) & O_ACCMODE) != O_RDONLY;
            if (1 + w > how) how = 1 + w;
        }
    return how;
}
static int locked(void) { g_last = 0xE02; errno = EIO; return -1; }

int __real_open(const char *path, int flags, ...) {
    struct stat st;
    int how;
    g_last = 0;
    if (__real_stat(path, &st) == 0 && S_ISDIR(st.st_mode)) { errno = ENOENT; return -1; }
    how = open_as(path);
    if (how == 2 || (how == 1 && (flags & O_ACCMODE) != O_RDONLY)) return locked();
    if (flags & (O_CREAT | O_TRUNC)) change();
    return open(path, flags, 0600);
}
int __real_close(int fd) { return close(fd); }
int __real_fsync(int fd) { return fsync(fd); }
int __real_rename(const char *from, const char *to) {
    struct stat st;
    g_last = 0;
    if (g_fail_rename == 0) { g_fail_rename = -1; errno = EIO; return -1; }
    if (g_fail_rename > 0) g_fail_rename--;
    if (__real_stat(to, &st) == 0) { errno = EEXIST; return -1; }
    if (open_as(from)) return locked();
    change();
    return rename(from, to);
}
/* The console's stat opens the file for reading, so it fails while the file is open for writing. */
int __real_stat(const char *p, struct stat *st);
int __real_lstat(const char *p, struct stat *st);
int __wrap_stat(const char *p, struct stat *st);
int __wrap_lstat(const char *p, struct stat *st);
int card_stat(const char *p, struct stat *st) {
    g_last = 0;
    if (open_as(p) == 2) return locked();
    return __real_stat(p, st);
}
int card_lstat(const char *p, struct stat *st) { return card_stat(p, st); }

int __wrap_unlink(const char *p) {
    if (open_as(p)) return locked();
    change();
    return remove(p);
}

/* A copy of a descriptor shares its handle, and the position in it. Here one file has one handle. */
__handle *__get_handle(int fd) {
    static __handle handles[4096];
    struct stat st;
    return fstat(fd, &st) == 0 ? &handles[st.st_ino % 4096] : NULL;
}
/* Every seek hands over to the other threads, so that a transfer without the right lock lands elsewhere. */
static int g_slow_seek;
off_t __real_lseek(int fd, off_t off, int how);
off_t __wrap_lseek(int fd, off_t off, int how) {
    off_t at = __real_lseek(fd, off, how);
    if (g_slow_seek) usleep(50);
    return at;
}
#define PIECE 16
#define PIECES 200
#define WRITERS 4
static int g_shared, g_mixed_up;
/* As AVA1's workers do: each piece through a copy of its own. */
static void *pieces(void *arg) {
    int i;
    for (i = (int)(size_t)arg; i < PIECES; i += WRITERS) {
        char b[PIECE], back[PIECE];
        int fd = dup(g_shared);
        memset(b, 'a' + i % 26, sizeof b);
        if (pwrite(fd, b, PIECE, i * PIECE) != PIECE || pread(fd, back, PIECE, i * PIECE) != PIECE ||
            memcmp(b, back, PIECE) != 0)
            __atomic_store_n(&g_mixed_up, 1, __ATOMIC_RELAXED);
        close(fd);
    }
    return NULL;
}

static void put(const char *p, const char *text) {
    FILE *f = fopen(p, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}
static int holds(const char *p, const char *text) {
    char b[64] = {0};
    FILE *f = fopen(p, "r");
    if (!f) return 0;
    (void)!fread(b, 1, sizeof b - 1, f);
    fclose(f);
    return strcmp(b, text) == 0;
}
/* A folder that breaks for good after `g_break` entries; -1: none does. */
static int g_break = -1;
struct dirent *__real_readdir(DIR *d);
struct dirent *card_readdir(DIR *d) {
    if (g_break == 0) { errno = EIO; return NULL; }
    if (g_break > 0) g_break--;
    return __real_readdir(d);
}
static int entries(const char *dir) {
    DIR *d = opendir(dir);
    int n = 0;
    while (readdir(d)) n++;
    closedir(d);
    return n - 2;
}

int main(void) {
    char b[8] = {0};
    int fd;
    int cut, cuts = 0;
    struct stat st;
    const char *base = getenv("TMPDIR");
    char tmpl[256];
    snprintf(tmpl, sizeof tmpl, "%s/ns2posix-XXXXXX", base ? base : "/tmp");
    assert(mkdtemp(tmpl) && chdir(tmpl) == 0);
    mkdir("state", 0700);
    mkdir("d", 0700);
    assert(nx_posix_init("state") == 0);

    /* pread and pwrite leave the offset alone. */
    fd = __wrap_open("d/x", O_RDWR | O_CREAT, 0600);
    assert(write(fd, "abcdef", 6) == 6 && lseek(fd, 1, SEEK_SET) == 1);
    assert(pwrite(fd, "ZZ", 2, 4) == 2 && pread(fd, b, 6, 0) == 6 && strcmp(b, "abcdZZ") == 0);
    assert(lseek(fd, 0, SEEK_CUR) == 1);
    /* An open file says so, not "I/O error". */
    assert(__wrap_open("d/x", O_WRONLY, 0) < 0 && errno == EBUSY);
    assert(__wrap_stat("d/x", &st) == 0 && S_ISREG(st.st_mode) && st.st_size == 6);
    __wrap_close(fd);
    assert(__wrap_stat("d/none", &st) < 0 && errno == ENOENT);
    assert(__wrap_open("d/none", O_RDONLY, 0) < 0 && errno == ENOENT);

    /* Several threads, each with a copy of the descriptor: every piece in its own place. */
    {
        pthread_t t[WRITERS];
        int i, k;
        char c;
        g_shared = __wrap_open("d/many", O_RDWR | O_CREAT, 0600);
        g_slow_seek = 1;
        for (i = 0; i < WRITERS; i++) assert(pthread_create(&t[i], NULL, pieces, (void *)(size_t)i) == 0);
        for (i = 0; i < WRITERS; i++) assert(pthread_join(t[i], NULL) == 0);
        g_slow_seek = 0;
        assert(!g_mixed_up);
        for (i = 0; i < PIECES; i++)
            for (k = 0; k < PIECE; k++) assert(pread(g_shared, &c, 1, i * PIECE + k) == 1 && c == 'a' + i % 26);
        assert(__wrap_close(g_shared) == 0 && remove("d/many") == 0);
    }

    /* A folder can be "opened" and synced; a file's fsync stays a file's. */
    fd = __wrap_open("d", O_RDONLY, 0);
    assert(fd >= 0 && __wrap_fsync(fd) == 0 && g_commits == 1 && __wrap_close(fd) == 0);
    fd = __wrap_open("d/x", O_RDONLY, 0);
    assert(__wrap_fsync(fd) == 0 && g_commits == 1);
    __wrap_close(fd);

    /* A mounted save: read through its path, never written, gone when it is closed. */
#define SAVE NS2_SAVES_DIR "/0000000000000007"
    mkdir("sv:", 0700); mkdir("sv:/slot", 0700); put("sv:/slot/a", "save");
    assert(__wrap_stat(SAVE, &st) < 0 && errno == ENOENT);
    nx_posix_folder(1, SAVE, "sv");
    assert(__wrap_stat(SAVE, &st) == 0 && S_ISDIR(st.st_mode));
    assert(__wrap_lstat(SAVE "/slot/a", &st) == 0 && S_ISREG(st.st_mode) && st.st_size == 4);
    assert(entries(SAVE) == 1 && entries(SAVE "/slot") == 1);
    fd = __wrap_open(SAVE "/slot/a", O_RDONLY, 0);
    assert(fd >= 0 && pread(fd, b, 4, 0) == 4 && memcmp(b, "save", 4) == 0 && __wrap_close(fd) == 0);
    assert(__wrap_open(SAVE "/slot/a", O_RDWR, 0) < 0 && errno == EROFS);
    assert(__wrap_open(SAVE "/new", O_WRONLY | O_CREAT, 0600) < 0 && errno == EROFS);
    /* Deeper than the console opens: left out, and counted until the save is closed. */
    {
        char deep[900] = SAVE "/";
        memset(deep + strlen(deep), 'A', 760);
        assert(__wrap_lstat(deep, &st) < 0 && errno == ENAMETOOLONG && nx_posix_too_deep(1) == 0); /* 761 long: the PC's own limit */
        memset(deep + strlen(deep), 'A', 10);
        assert(__wrap_lstat(deep, &st) == 0 && !S_ISDIR(st.st_mode) && !S_ISREG(st.st_mode) && nx_posix_too_deep(1) == 1);
    }
    assert(__wrap_stat(SAVE "8", &st) < 0 && errno == ENOENT); /* another save's path */
    /* In use for as long as a file or a listing is open, also after it was given up. */
    {
        DIR *d = opendir(SAVE);
        assert(nx_posix_users(1) == 1);
        fd = __wrap_open(SAVE "/slot/a", O_RDONLY, 0);
        assert(fd >= 0 && nx_posix_users(1) == 2);
        nx_posix_folder(1, NULL, NULL);
        assert(opendir(SAVE) == NULL && __wrap_open(SAVE "/slot/a", O_RDONLY, 0) < 0 && nx_posix_users(1) == 2);
        assert(readdir(d) && closedir(d) == 0 && nx_posix_users(1) == 1);
        assert(pread(fd, b, 4, 0) == 4 && __wrap_close(fd) == 0 && nx_posix_users(1) == 0);
    }
    assert(__wrap_open(SAVE "/slot/a", O_RDONLY, 0) < 0 && errno == ENOENT && opendir(SAVE) == NULL);
    remove("sv:/slot/a"); remove("sv:/slot"); remove("sv:");
    /* A folder that cannot be read to its end shows an entry that is not there; its end is no error. */
    {
        DIR *d = opendir("d");
        struct dirent *e;
        g_break = 1;
        assert(readdir(d) && (e = readdir(d)) && __wrap_lstat(e->d_name, &st) < 0);
        assert(readdir(d) == NULL && closedir(d) == 0); /* told once: a loop to the end does end */
        d = opendir("d");
        assert(readdir(d) && lstat(e->d_name, &st) < 0 && closedir(d) == 0);
        g_break = -1;
    }
    /* A file another program writes to: a walk hears of a file without permissions, opening it still fails. */
    put("d/held", "x");
    fd = open("d/held", O_WRONLY);
    assert(__wrap_lstat("d/held", &st) == 0 && S_ISREG(st.st_mode) && (st.st_mode & 07777) == 0 && st.st_size == 0);
    assert(__wrap_stat("d/held", &st) < 0 && __wrap_open("d/held", O_RDONLY, 0) < 0 && errno == EBUSY);
    close(fd);
    assert(__wrap_lstat("d/held", &st) == 0 && (st.st_mode & 0400) && st.st_size == 1);
    remove("d/held");
    assert(__wrap_lstat("d/held", &st) < 0 && errno == ENOENT);
    /* The helper's own folder is neither file nor folder to a walk. */
    assert(__wrap_lstat(NS2_STATE_DIR, &st) == 0 && !S_ISDIR(st.st_mode) && !S_ISREG(st.st_mode));

    /* Folders: onto an empty one yes, onto a full one no. */
    mkdir("e", 0700); mkdir("f", 0700); put("e/1", "1");
    assert(__wrap_rename("e", "f") == 0 && holds("f/1", "1"));
    mkdir("e", 0700);
    assert(__wrap_rename("e", "f") < 0 && errno == ENOTEMPTY && holds("f/1", "1"));

    /* Replacing a file whose old descriptor is still open (AVA1's journal). */
    put("d/j", "old"); put("d/j.tmp", "new");
    fd = __wrap_open("d/j", O_WRONLY | O_APPEND, 0);
    assert(__wrap_rename("d/j.tmp", "d/j") == 0 && holds("d/j", "new") && __wrap_close(fd) == 0);
    /* When it fails, that descriptor still writes to the old file, where it was. */
    put("d/j", "old"); put("d/j.tmp", "new");
    fd = __wrap_open("d/j", O_RDWR, 0);
    assert(lseek(fd, 3, SEEK_SET) == 3);
    g_fail_rename = 2; /* the first try, the old file aside, then this one */
    assert(__wrap_rename("d/j.tmp", "d/j") < 0 && errno == EIO);
    assert(write(fd, "er", 2) == 2 && __wrap_close(fd) == 0 && holds("d/j", "older") && holds("d/j.tmp", "new"));
    remove("d/j"); remove("d/j.tmp"); remove("d/x");

    /* The power goes before each change in turn: a child process makes the replacement and dies there. */
    for (cut = 0;; cut++) {
        int how, done;
        pid_t child;
        put("d/t", "old"); put("d/t.tmp", "new");
        if ((child = fork()) == 0) {
            g_left = cut;
            _exit(__wrap_rename("d/t.tmp", "d/t") == 0 ? 0 : 1);
        }
        assert(waitpid(child, &how, 0) == child && WIFEXITED(how));
        done = WEXITSTATUS(how) == 0;
        assert(done || WEXITSTATUS(how) == POWER_CUT);
        assert(nx_posix_init("state") == 0);
        assert(holds("d/t", "new") || (holds("d/t", "old") && holds("d/t.tmp", "new")));
        assert(access("d/t.ns2old", F_OK) != 0 && access("state/replacing", F_OK) != 0);
        remove("d/t"); remove("d/t.tmp");
        assert(entries("d") == 0);
        if (done) break;
        cuts++;
    }
    assert(cuts == 5); /* intent made, old aside, new in place, old deleted, intent deleted */

    /* An intent cut short while it was written: nothing had moved. */
    put("state/replacing", "d/half-a-na"); put("d/t", "old");
    assert(nx_posix_init("state") == 0 && holds("d/t", "old") && access("state/replacing", F_OK) != 0);
    /* A person's own file with our suffix is never overwritten. */
    put("d/t.ns2old", "theirs"); put("d/t.tmp", "new");
    assert(__wrap_rename("d/t.tmp", "d/t") < 0 && errno == EEXIST && holds("d/t.ns2old", "theirs") && holds("d/t", "old"));

    remove("d/t.ns2old"); remove("d/t.tmp"); remove("d/t"); remove("d"); remove("e"); remove("f/1"); remove("f");
    remove("state/folder"); remove("state");
    assert(chdir("/") == 0 && rmdir(tmpl) == 0);
    puts("nx_posix ok");
    return 0;
}
