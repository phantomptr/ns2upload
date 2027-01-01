#include "view.h"

#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "ava1_ns2_gen.h"
#include "qr.h"
#include "supporters.h"

/* The colours of the computer's page. Blue is what is on the console now, coral is what is from before. */
typedef struct {
    color_t page, ink, soft, rail, field, now, before, on;
} look_t;
static const look_t DARK = {RGB(0x1b222d), RGB(0xe8edf4), RGB(0xa3afc1), RGB(0x364152), RGB(0x252e3b), RGB(0x4bb9f2), RGB(0xff8171), RGB(0x10161f)};
static const look_t LIGHT = {RGB(0xe9edf2), RGB(0x1d2633), RGB(0x566275), RGB(0xc3ccd8), RGB(0xffffff), RGB(0x0873ad), RGB(0xc6372a), RGB(0xffffff)};

#define EDGE 96.f
#define RAIL 125.f /* the middle of the line of time */
#define LEFT 200.f
#define WIDE (VIEW_W - LEFT - EDGE)
#define COVER 216.f
#define GAP 28.f
#define TURN 6.2831853f

/* ---- small parts ----------------------------------------------------------------------------- */

static float middle(canvas_t *c, float x, float y, float size, color_t color, const char *s) {
    return paint_text(c, x - paint_width(size, s) / 2, y, size, color, s);
}
static float right(canvas_t *c, float x, float y, float size, color_t color, const char *s) {
    float at = x - paint_width(size, s);
    paint_text(c, at, y, size, color, s);
    return at;
}

/* The console between its controllers, as on the icon; `s` wide. */
static void logo(canvas_t *c, float x, float y, float s, color_t ink, color_t page) {
    float u = s / 196;
#define BOX(X, Y, W, H, R, C) paint_box(c, x + (X) * u, y + (Y) * u, (W) * u, (H) * u, (R) * u, C)
    BOX(0, 0, 32, 106, 18, ink);
    BOX(16, 0, 16, 106, 0, ink);
    BOX(164, 0, 32, 106, 18, ink);
    BOX(164, 0, 16, 106, 0, ink);
    BOX(37, 4, 122, 20, 0, ink);
    BOX(37, 30, 122, 98, 13, ink);
    paint_dot(c, x + 16 * u, y + 26 * u, 7 * u, page);
    paint_dot(c, x + 180 * u, y + 56 * u, 7 * u, page);
#undef BOX
}

/* A button of the controller and what it does; returns where the next one starts. */
static float button(canvas_t *c, float x, float y, const char *key, const char *does, color_t fill, const look_t *l, color_t words) {
    float w = paint_width(26, key) + 26;
    if (w < 46) w = 46;
    paint_box(c, x, y - 32, w, 46, 23, fill);
    middle(c, x + w / 2, y, 26, l->on, key);
    return paint_text(c, x + w + 14, y, 30, words, does) + 52;
}

static void bar(canvas_t *c, float x, float y, float w, float part, color_t color, const look_t *l) {
    paint_box(c, x, y, w, 18, 9, l->rail);
    if (part > 0) paint_box(c, x, y, w * (part > 1 ? 1 : part) < 18 ? 18 : w * (part > 1 ? 1 : part), 18, 9, color);
}
/* Nobody knows how much is still to come: lights go along it instead. */
static void stream(canvas_t *c, float x, float y, float w, double t, int out, color_t color, const look_t *l) {
    int i;
    paint_box(c, x, y, w, 18, 9, l->rail);
    for (i = 0; i < 9; i++) {
        float at = (float)fmod(t * .22 + i / 9., 1), glow = sinf(at * TURN / 2);
        if (!out) at = 1 - at;
        paint_box(c, x + at * (w - 90), y, 90, 18, 9, paint_fade(color, glow));
    }
}

static void size_text(uint64_t n, char *out, size_t cap) {
    if (n >= 1000000000) snprintf(out, cap, "%.1f GB", (double)n / 1e9);
    else if (n >= 1000000) snprintf(out, cap, n < 10000000 ? "%.1f MB" : "%.0f MB", (double)n / 1e6);
    else snprintf(out, cap, "%" PRIu64 " KB", (n + 999) / 1000);
}

/* "today at 14:20", "yesterday at 9:05", "on 26 December at 8:00"; or without the hour */
static void when(time_t t, time_t now, int hour, char *out, size_t cap) {
    static const char *const month[] = {"January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"};
    struct tm a, b, y;
    time_t before = now - 86400;
    localtime_r(&t, &a);
    localtime_r(&now, &b);
    localtime_r(&before, &y);
    if (a.tm_year == b.tm_year && a.tm_yday == b.tm_yday) snprintf(out, cap, hour ? "today at %d:%02d" : "today", a.tm_hour, a.tm_min);
    else if (a.tm_year == y.tm_year && a.tm_yday == y.tm_yday) snprintf(out, cap, hour ? "yesterday at %d:%02d" : "yesterday", a.tm_hour, a.tm_min);
    else {
        int n = a.tm_year == b.tm_year ? snprintf(out, cap, "on %d %s", a.tm_mday, month[a.tm_mon]) : snprintf(out, cap, "on %d %s %d", a.tm_mday, month[a.tm_mon], a.tm_year + 1900);
        if (hour && n > 0 && (size_t)n < cap) snprintf(out + n, cap - (size_t)n, " at %d:%02d", a.tm_hour, a.tm_min);
    }
}

/* A version's name is its time, "2026-12-26 14.20.05": said as one says it. */
static void of_version(const view_t *v, char *out, size_t cap) {
    struct tm t = {0};
    int s;
    if (sscanf(v->restore.version, "%d-%d-%d %d.%d.%d", &t.tm_year, &t.tm_mon, &t.tm_mday, &t.tm_hour, &t.tm_min, &s) == 6) {
        char at[80];
        t.tm_year -= 1900;
        t.tm_mon--;
        t.tm_isdst = -1;
        when(mktime(&t), v->now, 1, at, sizeof at);
        snprintf(out, cap, "As it was %s.", at);
    } else snprintf(out, cap, "As it was in the backup of %s.", v->restore.version);
}

static void header(canvas_t *c, const view_t *v, const look_t *l) {
    float x;
    logo(c, EDGE, 64, 58, l->ink, l->page);
    x = paint_text(c, EDGE + 82, 98, 38, l->ink, "NS2Upload");
    paint_text(c, x + 16, 98, 26, l->soft, NODE_VERSION);
    if (v->trouble[0]) return;
    if (!v->address[0]) right(c, VIEW_W - EDGE, 98, 30, l->before, "No network");
    else {
        char a[64];
        snprintf(a, sizeof a, "%s", v->address);
        x = right(c, VIEW_W - EDGE, 98, 30, l->soft, a);
        paint_dot(c, x - 24, 88, 8, l->now);
    }
}

/* ---- the home page --------------------------------------------------------------------------- */

static void now_part(canvas_t *c, const view_t *v, const look_t *l, double t) {
    char big[300], small[400], n[32];
    const restore_view_t *r = &v->restore;
    color_t color = l->ink;
    int moving = v->sending || v->receiving, ended = !v->restore_seen && (r->state == AVA1_RESTORE_DONE || r->state == AVA1_RESTORE_FAILED);
    if (!v->address[0]) {
        snprintf(big, sizeof big, "This console has no network");
        snprintf(small, sizeof small, "Connect it in the System Settings, to the network your computer is in.");
    } else if (moving) {
        const char *who = v->node.device[0] ? v->node.device : "your computer";
        snprintf(big, sizeof big, v->sending ? "Copying to %s" : "Receiving from %s", who);
        snprintf(small, sizeof small, "%s", v->what);
    } else if (ended && r->state == AVA1_RESTORE_DONE) {
        snprintf(big, sizeof big, "%s is back", r->what);
        of_version(v, small, sizeof small);
        color = l->before;
    } else if (ended) {
        snprintf(big, sizeof big, "Nothing was put back");
        snprintf(small, sizeof small, "%s", r->message);
        color = l->before;
    } else if (v->node.devices > 0) {
        snprintf(big, sizeof big, "Connected to %s", v->node.device);
        snprintf(small, sizeof small, v->node.devices > 1 ? "And to %d more. Start a backup or send files from there." : "Start a backup or send files from there.", v->node.devices - 1);
    } else {
        snprintf(big, sizeof big, "Ready for your computer");
        snprintf(small, sizeof small, v->known ? "Open NS2Upload there. It finds this console by itself." : "Three steps, only the first time:");
    }
    if (moving) {
        float pulse = (float)fmod(t * .7, 1);
        paint_dot(c, RAIL, 240, 26 + 34 * pulse, paint_fade(l->now, .5f * (1 - pulse)));
    }
    paint_dot(c, RAIL, 240, 34, l->page);
    paint_dot(c, RAIL, 240, 25, l->now);
    paint_fit(c, LEFT, 262, 66, WIDE, color, big);
    if (!moving) {
        paint_lines(c, LEFT, 326, 34, WIDE, 46, 2, l->soft, small);
        return;
    }
    size_text(v->rate, n, sizeof n);
    strcat(n, "/s");
    paint_fit(c, LEFT, 326, 34, right(c, VIEW_W - EDGE, 326, 34, l->ink, n) - LEFT - 40, l->soft, small);
    if (!v->sending && v->total > 0) bar(c, LEFT, 356, WIDE, (float)((double)v->got / (double)v->total), l->now, l);
    else stream(c, LEFT, 356, WIDE, t, v->sending, l->now, l);
}

static void cover(canvas_t *c, const view_t *v, const look_t *l, int i, float x, float y, float s, double t) {
    const game_t *g = &v->games[i];
    float r = 22;
    if (g->cover.px) paint_picture(c, &g->cover, x, y, s, s, r);
    else {
        char first[8];
        paint_box(c, x, y, s, s, r, l->field);
        paint_initial(g->name, first);
        if (first[0]) middle(c, x + s / 2, y + s / 2 + 32, 90, l->soft, first);
        else { /* a game card */
            paint_box(c, x + s * .32f, y + s * .27f, s * .36f, s * .46f, 12, l->rail);
            paint_box(c, x + s * .38f, y + s * .34f, s * .24f, s * .18f, 6, l->field);
        }
    }
    if (g->busy) {
        float turn = .5f + .5f * sinf((float)t * 5);
        paint_frame(c, x - 7, y - 7, s + 14, s + 14, r + 7, 7, paint_mix(l->rail, l->now, turn));
    } else if (i == v->selected) paint_frame(c, x - 7, y - 7, s + 14, s + 14, r + 7, 5, l->now);
    if (g->mark == MARK_NEW) {
        paint_dot(c, x + s - 8, y + 8, 21, l->page);
        paint_dot(c, x + s - 8, y + 8, 14, l->now);
    }
}

static void games_part(canvas_t *c, const view_t *v, const look_t *l, double t, float scroll) {
    char big[200], small[300], at[64];
    int i, fresh = 0;
    const game_t *g;
    for (i = 0; i < v->games_n; i++) fresh += v->games[i].mark == MARK_NEW;
    paint_dot(c, RAIL, 480, 22, l->page);
    paint_dot(c, RAIL, 480, 14, v->backup_at ? l->before : l->rail);
    if (v->backup_at) {
        when(v->backup_at, v->now, 1, at, sizeof at);
        snprintf(big, sizeof big, "Last backup %s", at);
        if (!v->listed) snprintf(small, sizeof small, "On %s.", v->backup_to);
        else if (!v->games_n) snprintf(small, sizeof small, "On %s. There are no game saves on this console.", v->backup_to);
        else if (fresh == 0) snprintf(small, sizeof small, v->games_n == 1 ? "On %s. Your game's save is in it." : "On %s. The saves of all %d games are in it.", v->backup_to, v->games_n);
        else snprintf(small, sizeof small, fresh == 1 ? "On %s. 1 game has saved since." : "On %s. %d games have saved since.", v->backup_to, fresh);
    } else {
        snprintf(big, sizeof big, "No backup seen yet");
        if (!v->listed) snprintf(small, sizeof small, "Reading your saves...");
        else if (!v->games_n) snprintf(small, sizeof small, "There are no game saves on this console.");
        else snprintf(small, sizeof small, v->games_n == 1 ? "1 game has a save here. Press Back up on your computer." : "%d games have saves here. Press Back up on your computer.", v->games_n);
    }
    paint_fit(c, LEFT, 496, 46, WIDE, l->ink, big);
    paint_fit(c, LEFT, 546, 32, WIDE, l->soft, small);
    if (!v->games_n) return;
    for (i = 0; i < v->games_n; i++) {
        float x = LEFT + 7 + ((float)i - scroll) * (COVER + GAP);
        if (x > VIEW_W || x + COVER < LEFT - COVER) continue;
        cover(c, v, l, i, x, 596, COVER, t);
    }
    /* What has gone by on the left goes behind the line of time. */
    if (scroll > .01f) {
        for (i = 0; i < 40; i++) paint_box(c, LEFT - 40 + (float)i, 570, 1, 262, 0, paint_fade(l->page, 1 - (float)i / 40));
        paint_box(c, 0, 570, LEFT - 40, 262, 0, l->page);
        paint_box(c, RAIL - 7, 560, 14, 280, 0, l->rail);
    }
    g = &v->games[v->selected < v->games_n ? v->selected : 0];
    paint_fit(c, LEFT, 872, 34, WIDE, l->ink, g->name[0] ? g->name : "A game that is no longer installed");
    at[0] = 0;
    if (g->saved_at) {
        when(g->saved_at, v->now, 0, at, sizeof at);
        snprintf(small, sizeof small, "Saved %s. ", at);
    } else small[0] = 0;
    snprintf(small + strlen(small), sizeof small - strlen(small), "%s",
             g->busy ? "Being copied now." : g->mark == MARK_NEW ? "Not in a backup yet." : g->mark == MARK_SAFE ? "In the last backup." : "");
    paint_fit(c, LEFT, 912, 28, WIDE, g->mark == MARK_NEW ? l->now : l->soft, small);
}

static void first_steps(canvas_t *c, const look_t *l) {
    static const char *const step[3][2] = {
        {"Get NS2Upload for your computer", "Scan the code with your phone, or open ns2upload.phantomptr.com"},
        {"Start it there", "It finds this Switch 2 by itself, when both are in the same network."},
        {"Press Y here", "Then type the code this TV shows on your computer."},
    };
    float q = 9, box = QR_N * q + 64, x0 = VIEW_W - EDGE - box, y0 = 420;
    int i, j;
    paint_box(c, x0, y0, box, box, 28, RGB(0xffffff));
    for (i = 0; i < QR_N; i++)
        for (j = 0; j < QR_N; j++)
            if (qr_rows[i][j] == '1') paint_box(c, x0 + 32 + (float)j * q, y0 + 32 + (float)i * q, q, q, 0, RGB(0x10161f));
    for (i = 0; i < 3; i++) {
        float y = 460 + 138 * (float)i;
        char n[2] = {(char)('1' + i), 0};
        paint_dot(c, RAIL, y, 34, l->page);
        paint_dot(c, RAIL, y, 27, l->now);
        middle(c, RAIL, y + 11, 30, l->on, n);
        paint_text(c, LEFT, y + 14, 42, l->ink, step[i][0]);
        paint_fit(c, LEFT, y + 64, 32, x0 - LEFT - 60, l->soft, step[i][1]);
    }
}

static void home(canvas_t *c, const view_t *v, const look_t *l, double t, float scroll) {
    int first = v->known == 0 && !v->backup_at;
    float x = EDGE;
    paint_box(c, RAIL - 7, 240, 14, first ? 498 : 650, 7, l->rail);
    now_part(c, v, l, t);
    if (first) first_steps(c, l);
    else games_part(c, v, l, t, scroll);
    if (v->background >= 0) {
        const char *s = v->gave_up ? "Background switched itself off: it ended badly soon after its start." :
                        v->background ? "Background is on: your computer can back up without NS2Upload being open." :
                        "Background is off: your computer can back up only while NS2Upload is open.";
        paint_fit(c, LEFT, 962, 26, WIDE, v->gave_up ? l->before : l->soft, s);
    }
    x = button(c, x, 1030, "Y", "Pair a computer", l->ink, l, l->ink);
    if (v->background >= 0) x = button(c, x, 1030, "\u2212", v->background ? "Background off" : "Background on", l->ink, l, l->ink);
    x = button(c, x, 1030, "R", "Thank you", l->ink, l, l->ink);
    if (!v->restore_seen && !v->sending && !v->receiving && (v->restore.state == AVA1_RESTORE_DONE || v->restore.state == AVA1_RESTORE_FAILED))
        x = button(c, x, 1030, "B", "OK", l->ink, l, l->ink);
    button(c, VIEW_W - EDGE - 46 - 14 - paint_width(30, "Close"), 1030, "+", "Close", l->ink, l, l->ink);
}

/* ---- questions ------------------------------------------------------------------------------- */

static void pairing(canvas_t *c, const view_t *v, const look_t *l, double t) {
    char s[200];
    int i;
    if (!v->node.asking[0]) {
        for (i = 0; i < 3; i++) {
            float p = (float)fmod(t * .35 + i / 3., 1);
            paint_dot(c, VIEW_W / 2.f, 400, 60 + 150 * p, paint_fade(l->now, .28f * (1 - p)));
        }
        logo(c, VIEW_W / 2.f - 70, 352, 140, l->ink, l->page);
        middle(c, VIEW_W / 2.f, 690, 66, l->ink, "Waiting for a new computer");
        middle(c, VIEW_W / 2.f, 756, 34, l->soft, "Choose this console in NS2Upload there. This stays open for two minutes.");
        if (v->address[0]) {
            snprintf(s, sizeof s, "Should it not find the console, type this address: %s", v->address);
            middle(c, VIEW_W / 2.f, 812, 34, l->soft, s);
        }
    } else {
        char digit[8];
        snprintf(s, sizeof s, "%s wants to connect", v->node.asking);
        paint_fit(c, VIEW_W / 2.f - fminf(paint_width(66, s), WIDE) / 2, 360, 66, WIDE, l->ink, s);
        middle(c, VIEW_W / 2.f, 426, 34, l->soft, "Type this code there. If it is not your computer, press B.");
        snprintf(digit, sizeof digit, "%06u", (unsigned)v->node.code % 1000000);
        for (i = 0; i < 6; i++) {
            char one[2] = {digit[i], 0};
            float x = VIEW_W / 2.f - 3 * 150 - 25 + (float)i * 150 + (i > 2 ? 50 : 0);
            paint_box(c, x + 9, 500, 132, 190, 24, l->field);
            middle(c, x + 75, 638, 120, l->now, one);
        }
    }
    button(c, VIEW_W - EDGE - 46 - 14 - paint_width(30, "Back"), 1030, "B", "Back", l->ink, l, l->ink);
}

static void restoring(canvas_t *c, const view_t *v, const look_t *l) {
    const restore_view_t *r = &v->restore;
    char s[300];
    float y;
    paint_box(c, RAIL - 7, 340, 14, 430, 7, l->rail);
    paint_dot(c, RAIL, 340, 34, l->page);
    paint_dot(c, RAIL, 340, 25, l->before);
    if (r->state == AVA1_RESTORE_ASKING) {
        snprintf(s, sizeof s, "Put %s back?", r->what);
        y = paint_lines(c, LEFT, 362, 66, WIDE, 80, 2, l->ink, s);
        of_version(v, s, sizeof s);
        paint_fit(c, LEFT, y + 72, 40, WIDE, l->before, s);
        {
            char put[40] = "", del[40] = "";
            if (r->puts) snprintf(put, sizeof put, "%u %s written", (unsigned)r->puts, r->puts == 1 ? "file is" : "files are");
            if (r->dels) snprintf(del, sizeof del, r->puts ? " and %u deleted" : r->dels == 1 ? "%u file is deleted" : "%u files are deleted", (unsigned)r->dels);
            snprintf(s, sizeof s, "%s%s%s. What is there now has just been backed up.", put, del, r->save ? " in this save" : "");
        }
        paint_lines(c, LEFT, y + 136, 34, WIDE, 46, 2, l->soft, s);
        paint_dot(c, RAIL, 770, 34, l->page);
        paint_dot(c, RAIL, 770, 25, l->now);
        paint_box(c, LEFT, 720, 420, 100, 26, l->before);
        paint_text(c, LEFT + 40, 783, 40, l->on, "X");
        paint_text(c, LEFT + 100, 783, 40, l->on, "Put it back");
        paint_box(c, LEFT + 450, 720, 420, 100, 26, l->field);
        paint_text(c, LEFT + 490, 783, 40, l->ink, "B");
        paint_text(c, LEFT + 550, 783, 40, l->ink, "No, leave it");
        return;
    }
    snprintf(s, sizeof s, "Putting %s back", r->what);
    y = paint_lines(c, LEFT, 362, 66, WIDE, 80, 2, l->ink, s);
    paint_text(c, LEFT, y + 72, 40, l->before, "Do not switch the console off.");
    bar(c, LEFT, y + 130, WIDE, r->total ? (float)r->done / (float)r->total : 0, l->before, l);
    snprintf(s, sizeof s, "%u of %u", (unsigned)r->done, (unsigned)r->total);
    paint_text(c, LEFT, y + 200, 34, l->soft, s);
}

/* ---- the people who pay for it --------------------------------------------------------------- */

static float clamp01(float v) { return v < 0 ? 0 : v > 1 ? 1 : v; }
static float noise(unsigned n) {
    n = (n ^ 61) ^ (n >> 16);
    n *= 9;
    n ^= n >> 4;
    n *= 0x27d4eb2d;
    n ^= n >> 15;
    return (float)(n % 10000) / 10000;
}

static void thanks(canvas_t *c, double t) {
    static const color_t sky = RGB(0x0d1220), white = RGB(0xf4f6ff), blue = RGB(0x4bb9f2), coral = RGB(0xff8171), soft = RGB(0xa9b4d0);
    const int columns = 2, n = (int)(sizeof SUPPORTERS / sizeof *SUPPORTERS);
    const float line = 66, top = 190, low = 960, height = (float)((n + columns - 1) / columns) * line + (low - top);
    float up = (float)fmod(t * 42, height);
    char s[120];
    int i;
    paint_clear(c, sky);
    for (i = 0; i < 260; i++) {
        float x = noise((unsigned)i * 3 + 1) * VIEW_W, y = (float)fmod(noise((unsigned)i * 3 + 2) * VIEW_H + t * (2 + 5 * noise((unsigned)i)), VIEW_H);
        paint_dot(c, x, y, 1 + 1.6f * noise((unsigned)i * 3 + 3), paint_fade(white, .18f + .4f * (.5f + .5f * sinf((float)t * (.6f + noise((unsigned)i)) + (float)i))));
    }
    /* A heart of stars: one for everybody, and some more that fill it. */
    for (i = 0; i < 420; i++) {
        float a = (i < 190 ? (float)i / 190 : noise((unsigned)i * 2 + 7001)) * TURN, fill = i < 190 ? 1 : sqrtf(noise((unsigned)i * 2 + 7002));
        float beat = 1 + .025f * sinf((float)t * 2.2f), sn = sinf(a);
        float x = 16 * sn * sn * sn, y = 13 * cosf(a) - 5 * cosf(2 * a) - 2 * cosf(3 * a) - cosf(4 * a);
        float glow = .35f + .65f * powf(.5f + .5f * sinf((float)t * (1 + 1.5f * noise((unsigned)i + 9)) + (float)i * 2.4f), 2);
        color_t star = paint_mix(blue, coral, clamp01(.5f + y / 30 + .3f * (noise((unsigned)i + 77) - .5f)));
        x = 510 + x * fill * 19 * beat;
        y = 560 - y * fill * 19 * beat;
        paint_dot(c, x, y, 9, paint_fade(star, .10f * glow));
        paint_dot(c, x, y, 2 + 2.6f * noise((unsigned)i + 40), paint_fade(star, glow));
    }
    middle(c, 510, 190, 66, white, "Thank you");
    middle(c, 510, 1000 - 30, 30, soft, "You keep NS2Upload and its sister apps going.");
    for (i = 0; i < n; i++) {
        float x = 1010 + (float)(i % columns) * 430, y = low - up + (float)(i / columns) * line, edge;
        if (y < top || y > low) continue;
        edge = fminf((y - top) / 90, (low - y) / 90);
        paint_fit(c, x, y, 34, 400, paint_fade(white, clamp01(edge)), SUPPORTERS[i]);
    }
    if (SUPPORTERS_MORE) {
        float y = low - up + (float)((n + columns - 1) / columns) * line;
        snprintf(s, sizeof s, "and %d who gave without a name", SUPPORTERS_MORE);
        if (y > top && y < low) paint_text(c, 1010, y, 34, paint_fade(soft, clamp01(fminf((y - top) / 90, (low - y) / 90))), s);
    }
    {
        look_t l = DARK;
        button(c, VIEW_W - EDGE - 46 - 14 - paint_width(30, "Back"), 1030, "B", "Back", white, &l, white);
    }
}

/* ---- all of it ------------------------------------------------------------------------------- */

static int asks(const view_t *v) { return v->restore.state == AVA1_RESTORE_ASKING || v->restore.state == AVA1_RESTORE_WORKING; }
static int pairs(const view_t *v) { return v->node.pairing_open || v->node.asking[0]; }

int view_moves(const view_t *v) {
    int i;
    if (v->trouble[0]) return 0;
    if (asks(v)) return v->restore.state == AVA1_RESTORE_WORKING;
    if (pairs(v)) return !v->node.asking[0];
    if (v->page == PAGE_THANKS || v->sending || v->receiving) return 1;
    for (i = 0; i < v->games_n; i++)
        if (v->games[i].busy) return 1;
    return 0;
}

void view_paint(canvas_t *c, const view_t *v, double t, float scroll) {
    const look_t *l = v->dark ? &DARK : &LIGHT;
    if (v->page == PAGE_THANKS && !v->trouble[0] && !asks(v) && !pairs(v)) {
        thanks(c, t);
        return;
    }
    paint_clear(c, l->page);
    header(c, v, l);
    if (v->trouble[0]) {
        paint_text(c, EDGE, 360, 66, l->before, "NS2Upload cannot start");
        paint_lines(c, EDGE, 440, 38, VIEW_W - 2 * EDGE, 54, 5, l->ink, v->trouble);
        button(c, VIEW_W - EDGE - 46 - 14 - paint_width(30, "Close"), 1030, "+", "Close", l->ink, l, l->ink);
    } else if (asks(v)) restoring(c, v, l);
    else if (pairs(v)) pairing(c, v, l, t);
    else home(c, v, l, t, scroll);
}

void view_closing(canvas_t *c, int dark) {
    const look_t *l = dark ? &DARK : &LIGHT;
    paint_clear(c, l->page);
    logo(c, VIEW_W / 2.f - 70, 430, 140, l->ink, l->page);
    middle(c, VIEW_W / 2.f, 620, 38, l->soft, "Closing...");
}
