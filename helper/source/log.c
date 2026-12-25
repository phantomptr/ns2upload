#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/iosupport.h>
#include <sys/stat.h>
#include <unistd.h>

#include "node.h"
#include "policy.h"

#define PENDING_CAP 32768
#define LOG_MAX (1u << 20) /* then it moves to log.old.txt */

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_line[NODE_LOG_LINES][NODE_LOG_COLS];
static unsigned g_at, g_col;
static char g_pending[PENDING_CAP];
static size_t g_npending, g_lost;

static ssize_t log_write(struct _reent *r, void *fd, const char *p, size_t n) {
    size_t i;
    (void)r;
    (void)fd;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < n; i++) {
        if (g_npending < sizeof g_pending) g_pending[g_npending++] = p[i];
        else g_lost++;
        if (p[i] == '\n') {
            /* These are for the log file: on the screen they say nothing to a person. */
            static const char *const quiet[] = {"[ava1]", "[end]", "[node]", "[restore]"};
            size_t k, n = sizeof quiet / sizeof *quiet;
            for (k = 0; k < n && strncmp(g_line[g_at], quiet[k], strlen(quiet[k])); k++) {}
            if (k == n) g_at = (g_at + 1) % NODE_LOG_LINES;
            g_col = 0;
            g_line[g_at][0] = 0;
        } else if (g_col + 1 < NODE_LOG_COLS) {
            g_line[g_at][g_col++] = p[i];
            g_line[g_at][g_col] = 0;
        }
    }
    pthread_mutex_unlock(&g_mu);
    return (ssize_t)n;
}

void log_start(void) {
    static const devoptab_t dev = {.name = "log", .write_r = log_write};
    devoptab_list[STD_ERR] = &dev;
    setvbuf(stderr, NULL, _IONBF, 0);
}

void log_flush(void) {
    static char out[PENDING_CAP];
    struct stat st;
    size_t n, lost;
    int fd;
    pthread_mutex_lock(&g_mu);
    n = g_npending;
    lost = g_lost;
    memcpy(out, g_pending, n);
    g_npending = g_lost = 0;
    pthread_mutex_unlock(&g_mu);
    if (n == 0) return;
    if (stat(NS2_LOG_FILE, &st) == 0 && st.st_size > LOG_MAX) (void)rename(NS2_LOG_FILE, NS2_STATE_DIR "/log.old.txt");
    /* No message on failure: it would come back here. */
    if ((fd = open(NS2_LOG_FILE, O_WRONLY | O_CREAT | O_APPEND, 0600)) < 0) return;
    (void)write(fd, out, n);
    close(fd);
    if (lost) fprintf(stderr, "[log] %zu bytes did not fit\n", lost);
}

void log_tail(char out[NODE_LOG_LINES][NODE_LOG_COLS]) {
    unsigned i;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < NODE_LOG_LINES; i++) memcpy(out[i], g_line[(g_at + 1 + i) % NODE_LOG_LINES], NODE_LOG_COLS);
    pthread_mutex_unlock(&g_mu);
}
