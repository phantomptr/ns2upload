#include "marks.h"

#include <fcntl.h>
#include <inttypes.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#include "ava1_data.h"
#include "ava1_ns2_gen.h"
#include "ava1_wire.h"
#include "policy.h"

#define MARKS NS2_STATE_DIR "/last-backup.txt"
#define PART 32768u /* of a picture, in one answer */

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static unsigned g_age;
unsigned marks_age(void) { return __atomic_load_n(&g_age, __ATOMIC_SEQ_CST); }

/* A line with the time and the computer, then one for each save. */
static int write_all(const char *to, const ava1_backup_done_t *b, uint32_t n) {
    const size_t cap = 128 + (size_t)n * 40;
    char *text = malloc(cap);
    ava1_saved_state_t s;
    ava1_r_t r;
    size_t len;
    int fd, ok;
    if (!text) return -1;
    len = (size_t)snprintf(text, cap, "%lld %s\n", (long long)time(NULL), to);
    ava1_r_init(&r, b->saves, b->saves_len);
    while (len < cap && ava1_saved_state_next(&r, &s) == 1) len += (size_t)snprintf(text + len, cap - len, "%016" PRIx64 " %" PRIu64 "\n", s.save_id, s.commit);
    if (len >= cap) len = cap - 1; /* a line has at most 38 letters: never */
    if ((ok = (fd = open(MARKS ".new", O_WRONLY | O_CREAT | O_TRUNC, 0600)) >= 0)) {
        ok = write(fd, text, len) == (ssize_t)len && fsync(fd) == 0;
        ok = close(fd) == 0 && ok;
    }
    free(text);
    return ok && rename(MARKS ".new", MARKS) == 0 ? 0 : -1;
}

static int done(const uint8_t *body, uint32_t len) {
    ava1_backup_done_t b;
    char to[64];
    uint32_t n;
    int rc;
    if (ava1_backup_done_decode(body, len, &b) != 0 || ava1_saved_state_count(b.saves, b.saves_len, &n) != 0) return AVA1_ERR_PROTOCOL;
    snprintf(to, sizeof to, "%.*s", (int)b.computer_len, (const char *)b.computer);
    ava1_text_clean(to);
    pthread_mutex_lock(&g_mu);
    rc = write_all(to, &b, n);
    pthread_mutex_unlock(&g_mu);
    if (rc != 0) return AVA1_ERR_IO;
    __atomic_add_fetch(&g_age, 1, __ATOMIC_SEQ_CST);
    return AVA1_STATUS_OK;
}

void marks_free(marks_t *m) {
    free(m->saves);
    memset(m, 0, sizeof *m);
}
void marks_load(marks_t *m) {
    struct stat st;
    char *text = NULL, *line, *end;
    ssize_t n = -1;
    int fd;
    memset(m, 0, sizeof *m);
    pthread_mutex_lock(&g_mu);
    if ((fd = open(MARKS, O_RDONLY, 0)) >= 0) {
        if (fstat(fd, &st) == 0 && st.st_size > 0 && st.st_size < 1 << 20 && (text = malloc((size_t)st.st_size + 1))) n = read(fd, text, (size_t)st.st_size);
        close(fd);
    }
    pthread_mutex_unlock(&g_mu);
    if (n > 0) {
        text[n] = 0;
        m->at = (time_t)strtoll(text, &line, 10);
        end = line + strcspn(line, "\n");
        snprintf(m->to, sizeof m->to, "%.*s", (int)(end - line), line + (*line == ' '));
        m->to[strcspn(m->to, "\n")] = 0;
        m->saves = malloc((size_t)n / 18 * sizeof *m->saves + sizeof *m->saves);
        while (m->saves && *end && *(line = end + 1)) {
            saved_t s;
            if (sscanf(line, "%" SCNx64 " %" SCNu64, &s.save_id, &s.commit) == 2 && m->n < (uint32_t)n / 18) m->saves[m->n++] = s;
            end = line + strcspn(line, "\n");
        }
    }
    free(text);
}

uint8_t *marks_cover(uint64_t title_id, size_t *len) {
    NsApplicationControlData *d = malloc(sizeof *d);
    uint8_t *out = NULL;
    u64 got = 0;
    *len = 0;
    if (d && R_SUCCEEDED(nsInitialize())) {
        if (R_SUCCEEDED(nsGetApplicationControlData(NsApplicationControlSource_Storage, title_id, d, sizeof *d, &got)) && got > sizeof d->nacp &&
            got <= sizeof *d && (out = malloc(got - sizeof d->nacp)))
            memcpy(out, d->icon, *len = got - sizeof d->nacp);
        nsExit();
    }
    free(d);
    return out;
}

static int cover(const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_cover_ref_t r;
    ava1_game_cover_t c;
    ava1_w_t w;
    size_t n;
    uint8_t *all;
    int rc;
    if (ava1_cover_ref_decode(body, len, &r) != 0) return AVA1_ERR_PROTOCOL;
    all = marks_cover(r.title_id, &n);
    memset(&c, 0, sizeof c);
    c.size = (uint32_t)n;
    if (r.at < n) {
        c.part = all + r.at;
        c.part_len = n - r.at < PART ? (uint32_t)(n - r.at) : PART;
    } else c.part = (const uint8_t *)"";
    ava1_w_init(&w, out, cap);
    rc = ava1_game_cover_encode(&c, &w);
    free(all);
    if (rc != 0) return AVA1_ERR_INTERNAL;
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

int marks_rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    *out_len = 0;
    if (method == AVA1_METHOD_BACKUP_DONE) return done(body, len);
    if (method == AVA1_METHOD_GAME_COVER) return cover(body, len, out, cap, out_len);
    return -1;
}
