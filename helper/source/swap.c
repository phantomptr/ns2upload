#include "swap.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define PATH_CAP 1200
#define PLAN_MAX (16u << 20)
#define CHUNK (256u << 10)
#define BLOCK (16u << 10) /* a save counts its journal in blocks of this, and a file's entry costs one too */

/* ---- the plan ------------------------------------------------------------------------------- */

static int plain(const char *p) {
    if (*p != '/' || strchr(p, ':') || strchr(p, '\\') || strlen(p) > 767) return 0;
    while (*p) {
        size_t n = strcspn(++p, "/");
        if (n == 0 || (n == 1 && p[0] == '.') || (n == 2 && p[0] == '.' && p[1] == '.')) return 0;
        p += n;
    }
    return 1;
}

static char *read_all(const char *path) {
    struct stat st;
    char *b = NULL;
    size_t got = 0;
    ssize_t k = 1;
    int fd = open(path, O_RDONLY, 0);
    if (fd < 0) return NULL;
    if (fstat(fd, &st) == 0 && (uint64_t)st.st_size < PLAN_MAX && (b = malloc((size_t)st.st_size + 1))) {
        while (got < (size_t)st.st_size && (k = read(fd, b + got, (size_t)st.st_size - got)) > 0) got += (size_t)k;
        b[got] = 0;
        if (got != (size_t)st.st_size || strlen(b) != got) {
            free(b);
            b = NULL;
        }
    }
    close(fd);
    return b;
}

void plan_free(plan_t *p) {
    free(p->text);
    free(p->step);
    memset(p, 0, sizeof *p);
}

int plan_load(plan_t *p, const char *work, int (*allowed)(const char *), char *why, size_t cap) {
    char path[PATH_CAP], *line, *next;
    uint32_t lines = 0;
    memset(p, 0, sizeof *p);
    snprintf(path, sizeof path, "%s/new/plan", work);
    if (!(p->text = read_all(path))) {
        snprintf(why, cap, "The plan cannot be read");
        return -1;
    }
    for (line = p->text; *line; line++) lines += *line == '\n';
    if (strncmp(p->text, "ns2-restore 1\n", 14) != 0 || !(p->step = calloc(lines + 1, sizeof *p->step))) {
        snprintf(why, cap, "The plan is not one this version understands");
        goto bad;
    }
    for (line = p->text + 14; *line; line = next) {
        step_t *s = &p->step[p->n];
        char *end = strchr(line, '\n');
        if (!end) goto broken;
        *end = 0;
        next = end + 1;
        if (strncmp(line, "save ", 5) == 0 && !p->n && !p->save) {
            p->save = strtoull(line + 5, &end, 16);
            if (!p->save || *end) goto broken;
            continue;
        }
        if (strncmp(line, "dir ", 4) == 0) s->kind = 'm', s->path = line + 4;
        else if (strncmp(line, "del ", 4) == 0) s->kind = 'd', s->path = line + 4, p->dels++;
        else if (strncmp(line, "rmdir ", 6) == 0) s->kind = 'r', s->path = line + 6;
        else if (strncmp(line, "put ", 4) == 0) {
            s->kind = 'p';
            s->file = (unsigned)strtoul(line + 4, &end, 10);
            if (end == line + 4 || *end != ' ') goto broken;
            s->path = end + 1;
            p->puts++;
        } else goto broken;
        if (!plain(s->path)) goto broken;
        if (!p->save && !allowed(s->path)) {
            snprintf(why, cap, "%.200s must not be changed", s->path);
            goto bad;
        }
        p->n++;
    }
    if (p->n) return 0;
broken:
    snprintf(why, cap, "The plan is not valid");
bad:
    plan_free(p);
    return -1;
}

/* ---- files ----------------------------------------------------------------------------------- */

static int is_file(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISREG(st.st_mode);
}
static int is_folder(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISDIR(st.st_mode);
}

static int remove_tree(const char *path) {
    struct dirent *e;
    DIR *d;
    char *sub;
    int rc = 0;
    if (is_file(path)) return unlink(path);
    if (!(d = opendir(path))) return errno == ENOENT ? 0 : -1;
    if (!(sub = malloc(PATH_CAP))) rc = -1;
    while (rc == 0 && (e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        if (snprintf(sub, PATH_CAP, "%s/%s", path, e->d_name) >= PATH_CAP) rc = -1;
        else if (remove_tree(sub) == 0) {
            /* The folder changed under the open listing: read it from the start. */
            closedir(d);
            if (!(d = opendir(path))) rc = -1;
        } else rc = -1;
    }
    free(sub);
    if (d) closedir(d);
    return rc == 0 ? rmdir(path) : -1;
}

/* Makes the card's own changes last. */
static int settle(const char *work) {
    int fd = open(work, O_RDONLY, 0), rc = fd < 0 ? -1 : fsync(fd);
    if (fd >= 0) close(fd);
    return rc;
}

static void target(const swap_t *s, const step_t *st, char out[PATH_CAP]) { snprintf(out, PATH_CAP, "%s%s", s->prefix, st->path); }
static void old_of(const swap_t *s, uint32_t i, char out[PATH_CAP]) { snprintf(out, PATH_CAP, "%s/old/%u", s->work, (unsigned)i); }
static void new_of(const swap_t *s, const step_t *st, char out[PATH_CAP]) { snprintf(out, PATH_CAP, "%s/new/files/%u", s->work, st->file); }

/* What may be written to a save between two commits. */
static uint64_t room_of(const swap_t *s) { return s->journal / 2 > BLOCK * 4 ? s->journal / 2 : BLOCK * 4; }

/* Deletes a file of a save. */
static int drop(const swap_t *s, const char *path, uint64_t *pending) {
    if (*pending + BLOCK > room_of(s)) {
        if (s->commit() != 0) return -1;
        *pending = 0;
    }
    *pending += BLOCK;
    return unlink(path);
}

/* Copies a file; `pending` (a save's) counts what is not committed yet. */
static int copy(const swap_t *s, const char *from, const char *to, uint64_t *pending) {
    uint64_t room = room_of(s);
    size_t chunk = CHUNK;
    char *b;
    int in = -1, out = -1, rc = -1, err = 0;
    ssize_t k;
    while (pending && chunk > BLOCK && chunk + 2 * BLOCK > room) chunk /= 2;
    if (!(b = malloc(chunk))) return -1;
    if (pending && *pending + 2 * BLOCK > room) {
        if (s->commit() != 0) goto end;
        *pending = 0;
    }
    if ((in = open(from, O_RDONLY, 0)) < 0 || (out = open(to, O_WRONLY | O_CREAT | O_TRUNC, 0600)) < 0) goto end;
    if (pending) *pending += 2 * BLOCK;
    while ((k = read(in, b, chunk)) > 0) {
        if (pending && *pending + (uint64_t)k + BLOCK > room) {
            if (close(out) != 0) { out = -1; goto end; }
            out = -1;
            if (s->commit() != 0) goto end;
            *pending = 0;
            if ((out = open(to, O_WRONLY, 0)) < 0 || lseek(out, 0, SEEK_END) < 0) goto end;
        }
        if (write(out, b, (size_t)k) != k) goto end;
        if (pending) *pending += (uint64_t)k + BLOCK;
    }
    if (k == 0 && (pending || fsync(out) == 0)) rc = 0;
end:
    err = errno;
    if (in >= 0) close(in);
    if (out >= 0 && close(out) != 0) rc = -1;
    free(b);
    errno = err;
    return rc;
}

/* `a` has what `b` has; with `part` also when it ends before it does. */
static int is_like(const char *a, const char *b, int part) {
    char *x = malloc(2 * CHUNK);
    int fa = open(a, O_RDONLY, 0), fb = open(b, O_RDONLY, 0), eq = 0;
    if (x && fa >= 0 && fb >= 0)
        for (;;) {
            ssize_t k = read(fa, x, CHUNK), l = 0, m = 1;
            while (l < CHUNK && (m = read(fb, x + CHUNK + l, (size_t)(CHUNK - l))) > 0) l += m;
            if (k < 0 || m < 0 || k > l || (k < l && (!part || k == (ssize_t)CHUNK)) || memcmp(x, x + CHUNK, (size_t)k) != 0) break;
            if (k < (ssize_t)CHUNK) {
                eq = 1;
                break;
            }
        }
    if (fa >= 0) close(fa);
    if (fb >= 0) close(fb);
    free(x);
    return eq;
}

static int same(const char *a, const char *b) { return is_like(a, b, 0); }

/* ---- the exchange ----------------------------------------------------------------------------- */

static int mark(const char *work, uint64_t save) {
    char path[PATH_CAP], text[32];
    int fd, n = snprintf(text, sizeof text, "%016" PRIx64 "\n", save), rc = -1;
    snprintf(path, sizeof path, "%s/doing", work);
    if ((fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0600)) < 0) return -1;
    if (write(fd, text, (size_t)n) == n && fsync(fd) == 0) rc = 0;
    if (close(fd) != 0) rc = -1;
    return rc;
}

int swap_unfinished(const char *work, uint64_t *save) {
    char path[PATH_CAP], *text;
    snprintf(path, sizeof path, "%s/doing", work);
    if (!is_file(path)) return 0;
    /* Cut short while it was written: nothing had been changed yet, and undoing nothing is harmless. */
    text = read_all(path);
    *save = text && strlen(text) == 17 ? strtoull(text, NULL, 16) : 0;
    free(text);
    return 1;
}

int swap_forget(const char *work) {
    char path[PATH_CAP];
    snprintf(path, sizeof path, "%s/doing", work);
    return unlink(path) == 0 || errno == ENOENT ? 0 : -1;
}

/* A line for each step: date and size of the file it puts on the card. */
static int stamp(const swap_t *s, const plan_t *p) {
    enum { LINE = 44 }; /* two numbers of 20 digits */
    char path[PATH_CAP], *text = malloc((size_t)p->n * LINE + 1);
    size_t len = 0;
    uint32_t i;
    int fd, rc = -1;
    if (!text) return -1;
    for (i = 0; i < p->n; i++) {
        struct stat st = {0};
        new_of(s, &p->step[i], path);
        if (p->step[i].kind == 'p' && stat(path, &st) != 0) goto end;
        len += (size_t)snprintf(text + len, LINE, "%lld %lld\n", (long long)st.st_mtime, (long long)st.st_size);
    }
    snprintf(path, sizeof path, "%s/old/stamps", s->work);
    if ((fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0600)) < 0) goto end;
    if (write(fd, text, len) == (ssize_t)len && fsync(fd) == 0) rc = 0;
    if (close(fd) != 0) rc = -1;
end:
    free(text);
    return rc;
}

/* Has somebody written to a step's place on the card since? `line`: its stamp. */
static int card_changed(const swap_t *s, const step_t *st, uint32_t i, const char *line) {
    char to[PATH_CAP], old[PATH_CAP], from[PATH_CAP];
    long long date, size;
    struct stat now;
    target(s, st, to);
    old_of(s, i, old);
    new_of(s, st, from);
    if ((st->kind != 'p' && st->kind != 'd') || stat(to, &now) != 0) return 0;
    if (st->kind == 'd' || is_file(from)) return is_file(old); /* it was moved away, and there is one again */
    return line && sscanf(line, "%lld %lld", &date, &size) == 2 && (now.st_mtime != date || now.st_size != size);
}

/* The same for a save: a file is what it was, what it was to be, or as much of that as was written. */
static int save_changed(const swap_t *s, const plan_t *p) {
    char to[PATH_CAP], old[PATH_CAP], from[PATH_CAP];
    uint32_t i;
    for (i = 0; i < p->n; i++) {
        const step_t *st = &p->step[i];
        target(s, st, to);
        old_of(s, i, old);
        new_of(s, st, from);
        if ((st->kind != 'p' && st->kind != 'd') || !is_file(to)) continue;
        if (!is_like(to, old, 1) && (st->kind == 'd' || !is_like(to, from, 1))) return 1;
    }
    return 0;
}

/* One step on the card, by moving files: no time to speak of, and no space. */
static int card_step(const swap_t *s, const step_t *st, uint32_t i) {
    char to[PATH_CAP], old[PATH_CAP], from[PATH_CAP];
    target(s, st, to);
    old_of(s, i, old);
    switch (st->kind) {
    case 'm':
        return mkdir(to, 0755) == 0 || is_folder(to) ? 0 : -1;
    case 'd':
        return rename(to, old);
    case 'p':
        new_of(s, st, from);
        if (is_file(to) && rename(to, old) != 0) return -1;
        return rename(from, to);
    }
    return 0; /* rmdir comes when all is done */
}

/* One step in a save. What it replaces was copied to old/ and deleted before. */
static int save_step(const swap_t *s, const step_t *st, uint64_t *pending) {
    char to[PATH_CAP], from[PATH_CAP];
    target(s, st, to);
    switch (st->kind) {
    case 'm':
        *pending += BLOCK;
        return mkdir(to, 0755) == 0 || is_folder(to) ? 0 : -1;
    case 'p':
        new_of(s, st, from);
        return copy(s, from, to, pending);
    }
    return 0;
}

/* `left`: at a start. Counts the files that stay, because somebody wrote to them since. */
static int undo(const swap_t *s, const plan_t *p, uint32_t *left) {
    char to[PATH_CAP], old[PATH_CAP], from[PATH_CAP], *stamps = NULL;
    const char **line = NULL, *at;
    uint64_t pending = 0;
    uint32_t i;
    int rc = 0;
    if (left && !s->commit) {
        snprintf(old, sizeof old, "%s/old/stamps", s->work);
        if ((stamps = read_all(old)) && !(line = calloc(p->n, sizeof *line))) {
            free(stamps);
            return -1;
        }
        for (i = 0, at = stamps; at && *at && i < p->n; i++) {
            line[i] = at;
            if ((at = strchr(at, '\n'))) at++;
        }
    }
    /* A save may be too small for the old and the new files together. */
    for (i = 0; s->commit && i < p->n; i++) {
        const step_t *st = &p->step[i];
        target(s, st, to);
        old_of(s, i, old);
        if ((st->kind == 'p' || st->kind == 'd') && is_file(to) && !same(old, to) && drop(s, to, &pending) != 0) rc = -1;
    }
    for (i = p->n; i-- > 0;) {
        const step_t *st = &p->step[i];
        if (left && !s->commit && card_changed(s, st, i, line ? line[i] : NULL)) {
            ++*left;
            continue;
        }
        target(s, st, to);
        old_of(s, i, old);
        new_of(s, st, from);
        /* Folders: back before the files that go in them, and gone after. */
        if (st->kind == 'r' && !is_folder(to) && mkdir(to, 0755) != 0) rc = -1;
        if (st->kind == 'm') (void)rmdir(to);
        if (s->commit) {
            if (is_file(old) && !same(old, to) && copy(s, old, to, &pending) != 0) rc = -1;
        } else {
            /* The new file came here if it is no longer among the uploaded ones. */
            if (st->kind == 'p' && !is_file(from) && is_file(to) && rename(to, from) != 0) rc = -1;
            if (is_file(old) && rename(old, to) != 0) rc = -1;
        }
    }
    free(line);
    free(stamps);
    if (s->commit && s->commit() != 0) rc = -1;
    if (rc != 0 || (!s->commit && settle(s->work) != 0)) return -1;
    return swap_forget(s->work);
}
int swap_undo(const swap_t *s, const plan_t *p) { return undo(s, p, NULL); }

int swap_recover(const swap_t *s, const plan_t *p) {
    uint32_t left = 0;
    if (s->commit && save_changed(s, p)) return swap_forget(s->work) == 0 ? 1 : -1;
    if (undo(s, p, &left) != 0) return -1;
    return left > 0;
}

int swap_apply(const swap_t *s, const plan_t *p, char *why, size_t cap) {
    char a[PATH_CAP], b[PATH_CAP];
    uint64_t pending = 0;
    uint32_t i;
    int err;
    *s->done = 0;
    snprintf(a, sizeof a, "%s/old", s->work);
    if (remove_tree(a) != 0 || mkdir(a, 0700) != 0) {
        snprintf(why, cap, "%.100s: %s", a, strerror(errno));
        return -1;
    }
    /* Every reason to fail that can be seen beforehand. */
    for (i = 0; i < p->n; i++) {
        const step_t *st = &p->step[i];
        target(s, st, a);
        new_of(s, st, b);
        if ((st->kind == 'p' && !is_file(b)) || (st->kind == 'd' && !is_file(a)) || (st->kind == 'p' && is_folder(a)) ||
            (st->kind == 'm' && is_file(a))) {
            snprintf(why, cap, "%.200s is not what it was: make a new backup and try again", st->path);
            return -1;
        }
        old_of(s, i, b);
        if (s->commit && (st->kind == 'p' || st->kind == 'd') && is_file(a) && copy(s, a, b, NULL) != 0) {
            snprintf(why, cap, "The save cannot be copied to the SD card first: %s", strerror(errno));
            return -1;
        }
    }
    if ((!s->commit && stamp(s, p) != 0) || settle(s->work) != 0 || mark(s->work, p->save) != 0) {
        snprintf(why, cap, "The SD card cannot be written: %s", strerror(errno));
        snprintf(a, sizeof a, "%s/doing", s->work);
        (void)unlink(a);
        return -1;
    }
    /* A save may be too small for the old and the new files together. */
    for (i = 0; s->commit && i < p->n; i++) {
        target(s, &p->step[i], a);
        if ((p->step[i].kind == 'p' || p->step[i].kind == 'd') && is_file(a) && drop(s, a, &pending) != 0) goto failed;
    }
    for (i = 0; i < p->n; i++, ++*s->done) {
        const step_t *st = &p->step[i];
        if ((s->commit ? save_step(s, st, &pending) : card_step(s, st, i)) != 0) goto failed;
    }
    if (s->commit) {
        i = p->n;
        if (s->commit() != 0) goto failed;
        for (i = 0; i < p->n; i++) {
            target(s, &p->step[i], a);
            new_of(s, &p->step[i], b);
            if (p->step[i].kind == 'p' && !same(a, b)) {
                errno = EIO;
                goto failed;
            }
        }
    }
    for (i = 0; i < p->n; i++) { /* folders that are to go, the deepest first: what is still in one keeps it */
        target(s, &p->step[i], a);
        if (p->step[i].kind == 'r') (void)rmdir(a);
    }
    if (s->commit) (void)s->commit();
    if (!s->commit && settle(s->work) != 0) {
        i = p->n;
        goto failed;
    }
    snprintf(a, sizeof a, "%s/doing", s->work);
    if (unlink(a) == 0) return 0;
    i = p->n;
failed:
    err = errno;
    snprintf(why, cap, "%.200s: %s", i < p->n ? p->step[i].path : "The last step", err == EBUSY ? "in use" : strerror(err));
    return swap_undo(s, p) == 0 ? -1 : -2;
}

void swap_clean(const char *work) {
    static const char *const left[] = {"old", "new", "new.ava-part"};
    char path[PATH_CAP];
    size_t i;
    for (i = 0; i < sizeof left / sizeof *left; i++) {
        snprintf(path, sizeof path, "%s/%s", work, left[i]);
        if (remove_tree(path) != 0) fprintf(stderr, "[restore] cannot delete %s: %s\n", path, strerror(errno));
    }
}
