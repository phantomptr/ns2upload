#include "policy.h"

#include <string.h>
#include <strings.h>

/* `path` is `dir`, inside it, or a folder that contains it. Name by name, as a FAT card may see them: it ignores case
 * and dots and spaces at a name's end, and may take '\\' for '/'. */
static int touches(const char *path, const char *dir) {
    for (;;) {
        size_t p, d, next;
        path += strspn(path, "/\\");
        dir += strspn(dir, "/");
        if (!*path || !*dir) return 1;
        p = next = strcspn(path, "/\\");
        d = strcspn(dir, "/");
        while (p > 0 && (path[p - 1] == '.' || path[p - 1] == ' ')) p--;
        if (p != d || strncasecmp(path, dir, d) != 0) return 0;
        path += next;
        dir += d;
    }
}

/* Absolute, no empty, "." or ".." part, and no ':' (a device name; the card refuses it in names). */
static int plain(const char *path) {
    const char *p = path;
    if (*p != '/' || strchr(path, ':')) return 0;
    while (*p) {
        size_t n = strcspn(++p, "/");
        if ((n == 0 && *p) || (n == 1 && p[0] == '.') || (n == 2 && p[0] == '.' && p[1] == '.')) return 0;
        p += n;
    }
    /* A FAT32 card also knows ns2upload as NS2UPL~1. */
    return !(touches(path, "/config") && strchr(path, '~'));
}

int policy_is_state_dir(const char *path) { return strcasecmp(path, NS2_STATE_DIR) == 0; }
int policy_is_save(const char *path) {
    size_t n = strlen(NS2_SAVES_DIR);
    return strncmp(path, NS2_SAVES_DIR, n) == 0 && (path[n] == 0 || path[n] == '/');
}

/* A folder that contains the helper's own may be read: its walk leaves that one out (nx_posix.c). */
int policy_may_read(const char *path) {
    if (!plain(path)) return 0;
    return strcasecmp(path, NS2_LOG_FILE) == 0 || strcasecmp(path, NS2_STATE_DIR "/crash.txt") == 0 || strcasecmp(path, "/config") == 0 || !touches(path, NS2_STATE_DIR);
}

/* /Nintendo is the console's own: encrypted, and indexed by the system. /kaihen starts the homebrew
 * environment, and a half-replaced file there can keep it from starting. */
int policy_may_write(const char *path) {
    return strcmp(path, NS2_RESTORE_DIR) == 0 || (policy_may_restore(path) && !touches(path, "/kaihen"));
}
int policy_may_restore(const char *path) {
    return plain(path) && !touches(path, NS2_STATE_DIR) && !touches(path, NS2_SAVES_DIR) && !touches(path, "/Nintendo");
}
