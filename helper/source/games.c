#include "games.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>

#include "ava1_ns2_gen.h"
#include "ava1_thread.h"
#include "ava1_wire.h"
#include "saves.h"

#define STBI_ONLY_JPEG
#define STBI_ONLY_PNG
#define STBI_NO_STDIO
#define STBI_NO_GIF
#define STBI_MAX_DIMENSIONS 4096
#define STB_IMAGE_STATIC
#define STB_IMAGE_IMPLEMENTATION
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#include "../third_party/stb/stb_image.h"
#pragma GCC diagnostic pop

#define SAVES_EACH 16 /* of one game: one per user */
#define COVER_PX 256
#define AGAIN_MS 30000u
#define LIST_CAP (512u << 10)

typedef struct {
    game_t g;
    uint64_t title;
    uint64_t id[SAVES_EACH];
    int ids, looked; /* `looked`: for its cover */
} entry_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static entry_t g_games[GAMES_MAX];
static int g_n, g_listed;
static marks_t g_marks; /* without its saves */
static _Atomic int g_stop, g_quiet;
static pthread_t g_thread;
static int g_running;

static entry_t *entry_of(entry_t *in, int n, uint64_t title) {
    int i;
    for (i = 0; i < n; i++)
        if (in[i].title == title) return &in[i];
    return NULL;
}
static int newest_first(const void *a, const void *b) {
    const entry_t *x = a, *y = b;
    if (!x->g.name[0] != !y->g.name[0]) return x->g.name[0] ? -1 : 1; /* those that are no longer installed come last */
    return x->g.saved_at < y->g.saved_at ? 1 : x->g.saved_at > y->g.saved_at ? -1 : 0;
}

/* The console's list of saves, one entry for each game. */
static void list(void) {
    entry_t *now = calloc(GAMES_MAX, sizeof *now), *e;
    uint8_t *buf = malloc(LIST_CAP);
    ava1_save_list_t l;
    ava1_save_info_t s;
    ava1_r_t r;
    marks_t m;
    size_t len = 0;
    uint32_t k;
    int n = 0, i;
    marks_load(&m);
    if (now && buf && saves_rpc(AVA1_METHOD_SAVE_LIST, NULL, 0, buf, LIST_CAP, &len) == AVA1_STATUS_OK && ava1_save_list_decode(buf, len, &l) == 0) {
        ava1_r_init(&r, l.saves, l.saves_len);
        while (ava1_save_info_next(&r, &s) == 1) {
            mark_t mark = MARK_UNKNOWN;
            if (!(e = entry_of(now, n, s.title_id))) {
                if (n == GAMES_MAX) continue;
                e = &now[n++];
                e->title = s.title_id;
                e->looked = !s.title_id;
                snprintf(e->g.name, sizeof e->g.name, "%.*s", (int)s.title_len, (const char *)s.title);
                ava1_text_clean(e->g.name);
            }
            if (e->ids < SAVES_EACH) e->id[e->ids++] = s.save_id;
            if (s.has_saved_at && (time_t)s.saved_at > e->g.saved_at) e->g.saved_at = (time_t)s.saved_at;
            if (m.at && s.has_commit) {
                mark = MARK_NEW;
                for (k = 0; k < m.n; k++)
                    if (m.saves[k].save_id == s.save_id && m.saves[k].commit == s.commit) mark = MARK_SAFE;
            }
            /* One save that is not in it is enough for the game to need a backup. */
            if (mark == MARK_NEW || (mark == MARK_SAFE && e->g.mark == MARK_UNKNOWN)) e->g.mark = mark;
        }
        qsort(now, (size_t)n, sizeof *now, newest_first);
        pthread_mutex_lock(&g_mu);
        for (i = 0; i < n; i++)
            if ((e = entry_of(g_games, g_n, now[i].title))) {
                now[i].g.cover = e->g.cover;
                now[i].looked = e->looked;
                e->g.cover.px = NULL;
            }
        for (i = 0; i < g_n; i++) free(g_games[i].g.cover.px); /* of games that are gone */
        memcpy(g_games, now, sizeof g_games);
        g_n = n;
        g_listed = 1;
        free(g_marks.saves);
        g_marks = m;
        g_marks.saves = NULL;
        g_marks.n = 0;
        pthread_mutex_unlock(&g_mu);
    }
    marks_free(&m);
    free(buf);
    free(now);
}

/* Smaller, each pixel the mean of those it covers; or as it is. */
static picture_t shrunk(const uint8_t *from, int w, int h) {
    picture_t p = {NULL, w < COVER_PX ? w : COVER_PX, h < COVER_PX ? h : COVER_PX};
    int x, y, i, j;
    if (w < 1 || h < 1 || !(p.px = malloc((size_t)p.w * (size_t)p.h * sizeof *p.px))) return p;
    for (y = 0; y < p.h; y++)
        for (x = 0; x < p.w; x++) {
            int x0 = x * w / p.w, x1 = (x + 1) * w / p.w, y0 = y * h / p.h, y1 = (y + 1) * h / p.h;
            uint32_t r = 0, g = 0, b = 0, n = (uint32_t)((x1 - x0) * (y1 - y0));
            for (j = y0; j < y1; j++)
                for (i = x0; i < x1; i++) {
                    const uint8_t *q = from + ((size_t)j * (size_t)w + (size_t)i) * 3;
                    r += q[0], g += q[1], b += q[2];
                }
            p.px[y * p.w + x] = 0xff000000u | b / n << 16 | g / n << 8 | r / n;
        }
    return p;
}

/* Reads one cover that is still missing; 0: none is. */
static int one_cover(void) {
    uint64_t title = 0;
    picture_t p = {0};
    uint8_t *jpeg, *rgb;
    size_t len;
    entry_t *e;
    int i, w, h, had;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_n && g_games[i].looked; i++) {}
    if (i < g_n) title = g_games[i].title;
    pthread_mutex_unlock(&g_mu);
    if (!title) return 0;
    if ((jpeg = marks_cover(title, &len))) {
        if ((rgb = stbi_load_from_memory(jpeg, (int)len, &w, &h, &had, 3))) p = shrunk(rgb, w, h);
        else fprintf(stderr, "[screen] the picture of %016llx cannot be read: %s\n", (unsigned long long)title, stbi_failure_reason());
        stbi_image_free(rgb);
        free(jpeg);
    }
    pthread_mutex_lock(&g_mu);
    if ((e = entry_of(g_games, g_n, title)) && !e->looked) {
        e->g.cover = p;
        e->looked = 1;
    } else free(p.px);
    pthread_mutex_unlock(&g_mu);
    return 1;
}

static void *reader(void *arg) {
    unsigned seen = marks_age(), age;
    uint64_t at = 0;
    (void)arg;
    while (!g_stop) {
        age = marks_age();
        if (at == 0 || age != seen || (g_quiet && ava1_mono_ms() - at > AGAIN_MS)) {
            list();
            seen = age;
            at = ava1_mono_ms();
        } else if (!one_cover()) svcSleepThread(100000000);
    }
    return NULL;
}

void games_start(void) { g_running = ava1_thread_start(reader, NULL, &g_thread) == 0; }
void games_stop(void) {
    int i;
    g_stop = 1;
    if (g_running) pthread_join(g_thread, NULL);
    g_running = 0;
    for (i = 0; i < g_n; i++) free(g_games[i].g.cover.px);
    g_n = 0;
}

int games_get(game_t out[GAMES_MAX], int quiet, int *listed, marks_t *marks) {
    uint64_t open[8];
    int n = saves_open_now(open, 8), i, j, k;
    g_quiet = quiet;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_n; i++) {
        out[i] = g_games[i].g;
        for (j = 0; j < g_games[i].ids; j++)
            for (k = 0; k < n; k++) out[i].busy |= g_games[i].id[j] == open[k];
    }
    n = g_n;
    *listed = g_listed;
    *marks = g_marks;
    pthread_mutex_unlock(&g_mu);
    return n;
}

void games_of_save(uint64_t save_id, char *out, size_t cap) {
    int i, j;
    *out = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_n; i++)
        for (j = 0; j < g_games[i].ids; j++)
            if (g_games[i].id[j] == save_id) snprintf(out, cap, "%s", g_games[i].g.name);
    pthread_mutex_unlock(&g_mu);
}
