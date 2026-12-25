/* swap.c on the PC: whatever step the power goes at, and also when it goes again while that is undone, the
 * next start ends with all of the old files or all of the new ones. */
#include <assert.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "swap.h"

#define POWER_CUT 77
static int g_left = -1;          /* changes until the power goes; -1: it stays */
static const char *g_locked;     /* a file some program has open */
static int g_commits;
static long long g_room = -1;    /* what the save holds; -1: enough */
static uint64_t g_since, g_most; /* bytes written to the save since its last commit; the most there ever were */

static void change(void) {
    if (g_left == 0) _exit(POWER_CUT);
    if (g_left > 0) g_left--;
}
static int locked(const char *p) { return g_locked && strcmp(p, g_locked) == 0; }
int __real_unlink(const char *p);
int __real_rename(const char *a, const char *b);
int __real_mkdir(const char *p, mode_t m);
int __real_rmdir(const char *p);
int __real_open(const char *p, int f, ...);
ssize_t __real_write(int fd, const void *b, size_t n);
int __wrap_unlink(const char *p) {
    if (locked(p)) { errno = EBUSY; return -1; }
    change();
    return __real_unlink(p);
}
int __wrap_rename(const char *a, const char *b) {
    struct stat st;
    if (locked(a)) { errno = EBUSY; return -1; }
    assert(stat(b, &st) != 0); /* the card would refuse */
    change();
    return __real_rename(a, b);
}
int __wrap_mkdir(const char *p, mode_t m) { change(); return __real_mkdir(p, m); }
int __wrap_rmdir(const char *p) { change(); return __real_rmdir(p); }
int __wrap_open(const char *p, int f, ...) {
    va_list ap;
    int m;
    va_start(ap, f);
    m = va_arg(ap, int);
    va_end(ap);
    if ((f & O_ACCMODE) != O_RDONLY && locked(p)) { errno = EBUSY; return -1; }
    if (f & (O_CREAT | O_TRUNC)) change();
    return __real_open(p, f, m);
}
static long long used(void) {
    struct dirent *e;
    struct stat st;
    long long n = 0;
    char p[300];
    DIR *d = opendir("sv:");
    while (d && (e = readdir(d)))
        if (snprintf(p, sizeof p, "sv:/%s", e->d_name) > 0 && stat(p, &st) == 0 && S_ISREG(st.st_mode)) n += st.st_size;
    if (d) closedir(d);
    return n;
}
ssize_t __wrap_write(int fd, const void *b, size_t n) {
    char link[64], path[256] = {0};
    int save;
    change();
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    save = readlink(link, path, sizeof path - 1) > 0 && strstr(path, "/sv:/");
    if (save && g_room >= 0 && used() + (long long)n > g_room) { errno = ENOSPC; return -1; }
    if (save && (g_since += n) > g_most) g_most = g_since;
    return __real_write(fd, b, n);
}
static int commit(void) { g_commits++; g_since = 0; return 0; }

static void put(const char *p, const char *text, size_t n) {
    int fd = __real_open(p, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    assert(fd >= 0 && __real_write(fd, text, n) == (ssize_t)n && close(fd) == 0);
}
static void puts_(const char *p, const char *text) { put(p, text, strlen(text)); }

/* Everything in `dir` as text: names, and what is in the files. */
static void show(const char *dir, char *out, size_t cap) {
    struct dirent **e;
    int i, n = scandir(dir, &e, NULL, alphasort);
    assert(n >= 0);
    for (i = 0; i < n; i++) {
        char p[600], b[32] = {0};
        struct stat st;
        size_t l = strlen(out);
        if (e[i]->d_name[0] != '.') {
            snprintf(p, sizeof p, "%s/%s", dir, e[i]->d_name);
            assert(stat(p, &st) == 0);
            if (S_ISDIR(st.st_mode)) {
                snprintf(out + l, cap - l, "%s{", e[i]->d_name);
                show(p, out, cap);
                l = strlen(out);
                snprintf(out + l, cap - l, "}");
            } else {
                int fd = __real_open(p, O_RDONLY);
                assert(read(fd, b, sizeof b - 1) >= 0 && close(fd) == 0);
                snprintf(out + l, cap - l, "%s=%s#%lld;", e[i]->d_name, b, (long long)st.st_size);
            }
        }
        free(e[i]);
    }
    free(e);
}
static char *tree(const char *dir) {
    static char t[2][4000];
    static int k;
    k ^= 1;
    t[k][0] = 0;
    show(dir, t[k], sizeof t[k]);
    return t[k];
}

static int g_big;
static void before(const char *root, int save) {
    char p[300];
    char *big;
    assert(system("rm -rf work card sv:") == 0);
    __real_mkdir("work", 0700); __real_mkdir("work/new", 0700); __real_mkdir("work/new/files", 0700); __real_mkdir(root, 0700);
#define AT(x) (snprintf(p, sizeof p, "%s/%s", root, x), p)
    __real_mkdir(AT("app"), 0700); __real_mkdir(AT("app/new-in-it"), 0700); __real_mkdir(AT("app/new-in-it/deep"), 0700); __real_mkdir(AT("keep"), 0700);
    puts_(AT("app/a"), "old a"); puts_(AT("app/b"), "old b"); puts_(AT("app/new-in-it/x"), "added later"); puts_(AT("keep/k"), "kept");
    puts_("work/new/files/0", "NEW A"); puts_("work/new/files/1", "came back");
    big = malloc(g_big);
    memset(big, 'B', g_big);
    put("work/new/files/2", big, g_big);
    free(big);
    snprintf(p, sizeof p, "ns2-restore 1\n%sdir /app/gone\nput 0 /app/a\nput 1 /app/gone/c\nput 2 /app/big\ndel /app/b\ndel /app/new-in-it/x\nrmdir /app/new-in-it/deep\nrmdir /app/new-in-it\n",
             save ? "save 00000000000000ab\n" : "");
    puts_("work/new/plan", p);
}
static int allow(const char *p) { return strncmp(p, "/app", 4) == 0; }

static void all_cuts(const char *root, int save) {
    uint32_t done;
    char why[300], was[4000], will[4000];
    swap_t s = {.work = "work", .prefix = root, .commit = save ? commit : NULL, .journal = 512 << 10, .done = &done};
    plan_t p;
    uint64_t id;
    int cut, again, cuts = 0;
    before(root, save);
    strcpy(was, tree(root));
    assert(plan_load(&p, "work", allow, why, sizeof why) == 0 && p.n == 8 && p.puts == 3 && p.dels == 2 && p.save == (save ? 0xab : 0));
    g_most = g_since = 0;
    assert(swap_apply(&s, &p, why, sizeof why) == 0 && done == p.n && !swap_unfinished("work", &id));
    assert(g_most <= s.journal); /* never more in a save than its journal takes */
    plan_free(&p);
    strcpy(will, tree(root));
    assert(strstr(will, "a=NEW A#5;") && strstr(will, "gone{c=came back#9;}") && !strstr(will, "b=old") && !strstr(will, "new-in-it"));
    swap_clean("work");
    assert(strcmp(tree("work"), "") == 0);

    /* Something is in use: all of it is as before. */
    before(root, save);
    {
        char p1[100];
        snprintf(p1, sizeof p1, "%s/app/b", root);
        g_locked = p1;
        assert(plan_load(&p, "work", allow, why, sizeof why) == 0);
        assert(swap_apply(&s, &p, why, sizeof why) == -1 && strstr(why, "/app/b: in use") && strcmp(tree(root), was) == 0);
        assert(!swap_unfinished("work", &id));
        plan_free(&p);
        g_locked = NULL;
    }

    for (again = 0; again < 3; again++)
        for (cut = 0;; cut++) {
            int how, finished;
            pid_t child;
            before(root, save);
            if ((child = fork()) == 0) {
                g_left = cut;
                assert(plan_load(&p, "work", allow, why, sizeof why) == 0);
                _exit(swap_apply(&s, &p, why, sizeof why) == 0 ? 0 : 1);
            }
            assert(waitpid(child, &how, 0) == child && WIFEXITED(how));
            finished = WEXITSTATUS(how) == 0;
            assert(finished || WEXITSTATUS(how) == POWER_CUT);
            if (swap_unfinished("work", &id)) {
                assert(id == 0 || id == 0xab);
                assert(plan_load(&p, "work", allow, why, sizeof why) == 0);
                if (again && (child = fork()) == 0) { /* and the power goes while it is undone */
                    g_left = again == 1 ? cut % 5 : 1 + cut % 3;
                    _exit(swap_undo(&s, &p) == 0 ? 0 : 1);
                }
                if (again) assert(waitpid(child, &how, 0) == child && WIFEXITED(how) && WEXITSTATUS(how) != 1);
                if (swap_unfinished("work", &id)) assert(swap_undo(&s, &p) == 0);
                plan_free(&p);
                assert(strcmp(tree(root), was) == 0);
            } else {
                assert(strcmp(tree(root), was) == 0 || strcmp(tree(root), will) == 0);
            }
            assert(!swap_unfinished("work", &id));
            swap_clean("work");
            if (finished) break;
            cuts++;
        }
    printf("  %s: %d power cuts\n", save ? "save" : "card", cuts);
}

/* The power goes at every step, somebody uses the console, and only then NS2Upload is opened. */
static void played_since(const char *root, int save) {
    uint32_t done;
    char why[300], was[4000], a[100];
    swap_t s = {.work = "work", .prefix = root, .commit = save ? commit : NULL, .journal = 512 << 10, .done = &done};
    plan_t p;
    uint64_t id;
    int cut, how, left = 0, n = 0;
    snprintf(a, sizeof a, "%s/app/a", root);
    for (cut = 0;; cut++) {
        pid_t child;
        int rc;
        before(root, save);
        if ((child = fork()) == 0) {
            g_left = cut;
            assert(plan_load(&p, "work", allow, why, sizeof why) == 0);
            _exit(swap_apply(&s, &p, why, sizeof why) == 0 ? 0 : 1);
        }
        assert(waitpid(child, &how, 0) == child && WIFEXITED(how));
        if (WEXITSTATUS(how) == 0) break;
        if (!swap_unfinished("work", &id)) continue;
        n++;
        assert(plan_load(&p, "work", allow, why, sizeof why) == 0);
        puts_(a, "played since then");
        strcpy(was, tree(root));
        rc = swap_recover(&s, &p);
        assert(rc >= 0 && !swap_unfinished("work", &id));
        assert(strstr(tree(root), "a=played since then#17;"));
        if (save) assert(rc == 1 && strcmp(tree(root), was) == 0); /* all of it stays: half of two saves is none */
        else assert(strstr(tree(root), "b=old b#5;") && !strstr(tree(root), "gone{"));
        left += rc;
        plan_free(&p);
    }
    assert(n > 5 && left > 5);
    printf("  %s: %d power cuts with a change after them\n", save ? "save" : "card", n);
}

/* A save with no room for the old and the new files together: it is exchanged, and also undone. */
static void little_room(void) {
    static const char *const plans[] = {"put 0 /auto11\ndel /auto12\n", "del /auto12\nput 0 /auto11\n", "put 0 /auto11\nput 1 /auto12\n"};
    uint32_t done;
    char why[300], text[200], *big = malloc(80 << 10);
    swap_t s = {.work = "work", .prefix = "sv:", .commit = commit, .journal = 512 << 10, .done = &done};
    plan_t p;
    size_t i;
    memset(big, 'B', 80 << 10);
    for (i = 0; i < 2 * sizeof plans / sizeof *plans; i++) {
        const char *gone = i % 2 ? "work/new/files/0" : NULL; /* it fails at the end, when the files are compared */
        g_room = -1;
        assert(system("rm -rf work sv:") == 0);
        __real_mkdir("work", 0700); __real_mkdir("work/new", 0700); __real_mkdir("work/new/files", 0700); __real_mkdir("sv:", 0700);
        put("sv:/auto12", big, 80 << 10);
        put("work/new/files/0", big, 80 << 10);
        puts_("work/new/files/1", "small");
        snprintf(text, sizeof text, "ns2-restore 1\nsave 00000000000000ab\n%s", plans[i / 2]);
        puts_("work/new/plan", text);
        g_room = 100 << 10;
        assert(plan_load(&p, "work", allow, why, sizeof why) == 0);
        if (gone) {
            char was[4000];
            strcpy(was, tree("sv:"));
            g_locked = "sv:/auto11"; /* cannot be written, after auto12 has gone */
            assert(swap_apply(&s, &p, why, sizeof why) == -1 && strcmp(tree("sv:"), was) == 0);
            g_locked = NULL;
        } else assert(swap_apply(&s, &p, why, sizeof why) == 0 && strstr(tree("sv:"), "auto11="));
        plan_free(&p);
    }
    g_room = -1;
    free(big);
}

static int loads(const char *text) {
    char why[300] = "";
    plan_t p;
    puts_("work/new/plan", text);
    if (plan_load(&p, "work", allow, why, sizeof why) != 0) {
        assert(why[0]);
        return 0;
    }
    plan_free(&p);
    return 1;
}

int main(void) {
    const char *base = getenv("TMPDIR");
    char tmpl[256], cmd[300];
    snprintf(tmpl, sizeof tmpl, "%s/ns2swap-XXXXXX", base ? base : "/tmp");
    assert(mkdtemp(tmpl) && chdir(tmpl) == 0);
    g_big = 300 << 10;
    all_cuts("card", 0);
    g_big = 900 << 10; /* more than the save's journal: several commits */
    all_cuts("sv:", 1);
    assert(g_commits > 3);

    g_big = 300 << 10;
    played_since("card", 0);
    played_since("sv:", 1);
    little_room();

    before("card", 0);
    assert(loads("ns2-restore 1\ndel /app/x\n"));
    assert(!loads("") && !loads("ns2-restore 1\n") && !loads("ns2-restore 2\ndel /app/x\n"));
    assert(!loads("ns2-restore 1\ndel /app/x"));             /* cut short */
    assert(!loads("ns2-restore 1\ndel /other\n"));           /* not allowed */
    assert(!loads("ns2-restore 1\ndel /app/../other\n") && !loads("ns2-restore 1\ndel app\n") && !loads("ns2-restore 1\ndel /app/\n"));
    assert(!loads("ns2-restore 1\nput /app/x\n") && !loads("ns2-restore 1\ndel ns2sv0:/x\n") && !loads("ns2-restore 1\nmove /app/x\n"));
    assert(!loads("ns2-restore 1\ndel /app/x\nsave 1\n") && !loads("ns2-restore 1\nsave 0\ndel /app/x\n"));

    assert(chdir("/") == 0);
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", tmpl);
    assert(system(cmd) == 0);
    puts("swap ok");
    return 0;
}
