/* Draws every page of the TV with made-up things, into the folder it is given. Nothing may be drawn outside of the picture
 * (the sanitizer looks at that), and a page must not be empty. */
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../source/view.h"
#include "ava1_ns2_gen.h"

static canvas_t c;
/* A made-up game's cover: a sky, a sun or moon, and hills. */
static color_t *cover(unsigned n) {
    static const unsigned look[][5] = { /* sky above and below, sun, hills behind and in front */
        {0x1b2a5c, 0xf2916b, 0xffe3a8, 0x6a4a7c, 0x1d1f45}, {0x3aa6c9, 0xd8f3dc, 0xffffff, 0x4f9d69, 0x1f5f4a}, {0x2b1233, 0xc8553d, 0xf7b267, 0x7a2e3a, 0x260f1e},
        {0xf6c453, 0xfdf0c4, 0xf2545b, 0x9ab87a, 0x4c7a4f}, {0x0c1445, 0x4b5fb5, 0xf4f1de, 0x2b3a82, 0x0a1030}, {0}, {0x0f4c5c, 0x8ecae6, 0xfff3b0, 0x1d7a8c, 0x0a3440},
        {0xef798a, 0xf7d6bf, 0xffffff, 0xa9648f, 0x5a3a66}, {0x1a3c34, 0xa3b18a, 0xe9edc9, 0x588157, 0x1b2d24}, {0x240046, 0x9d4edd, 0xffd6ff, 0x5a189a, 0x180030}, {0x5b8fb9, 0xf1e3d3, 0xfcd29f, 0x8a7f8d, 0x3c4858},
        {0x333d4b, 0xaab7c4, 0xffffff, 0x5c6b7a, 0x222a33}};
    const unsigned *l = look[n];
    color_t *p = malloc(256 * 256 * 4);
    canvas_t k = {p, 256, 256, 256};
    float sun = 60 + (float)(n * 67 % 130);
    int x, y, h;
    for (y = 0; y < 256; y++)
        for (x = 0; x < 256; x++) p[y * 256 + x] = paint_mix(RGB(l[0]), RGB(l[1]), (float)y / 200);
    paint_dot(&k, sun, 96, 52, paint_fade(RGB(l[2]), .2f));
    paint_dot(&k, sun, 96, 34, RGB(l[2]));
    for (h = 0; h < 3; h++)
        for (x = 0; x < 256; x++) {
            float top = 138 + 34 * (float)h + 22 * sinf((float)x * (.018f + .006f * (float)h) + (float)(n * 2 + (unsigned)h * 2)) + 7 * sinf((float)x * .06f + (float)n);
            paint_box(&k, (float)x, top, 1, 256 - top, 0, paint_mix(RGB(l[3]), RGB(l[4]), (float)h / 2));
        }
    return p;
}
static void page(const char *folder, const char *name, const view_t *v, double t, float scroll) {
    char path[300];
    FILE *f;
    int i, other = 0;
    view_paint(&c, v, t, scroll);
    for (i = 1; i < VIEW_W * VIEW_H; i++) other += c.px[i] != c.px[0];
    assert(other > 1500); /* so much is there without letters, too */
    snprintf(path, sizeof path, "%s/%s.ppm", folder, name);
    assert((f = fopen(path, "wb")));
    fprintf(f, "P6 %d %d 255\n", VIEW_W, VIEW_H);
    for (i = 0; i < VIEW_W * VIEW_H; i++) fwrite(&c.px[i], 1, 3, f);
    fclose(f);
}
static void font(const char *path) {
    FILE *f = fopen(path, "rb");
    long n;
    char *b;
    if (!f) return;
    fseek(f, 0, SEEK_END);
    n = ftell(f);
    rewind(f);
    b = malloc((size_t)n);
    assert(fread(b, 1, (size_t)n, f) == (size_t)n && paint_font(b, (size_t)n));
    fclose(f);
}

int main(int argc, char **argv) {
    static const char *const names[] = {"Lantern Harbor", "Mosswick Racers", "The Long Quiet of Ember Hollow: Definitive Edition", "Pocket Orchard", "星の郵便局", "Tidebreaker", "Kettle & Crow", "Nine Small Bridges", "Overgrown", "Paper Comet", "Slow Train", ""};
    static game_t games[12];
    const char *out = argc > 1 ? argv[1] : ".";
    view_t v, w;
    int i;
    setenv("TZ", "UTC", 1);
    font("/usr/share/fonts/opentype/noto/NotoSansCJK-Medium.ttc"); /* the console has its own; without any, the letters are missing */
    c.px = malloc(VIEW_W * VIEW_H * 4);
    c.w = c.stride = VIEW_W;
    c.h = VIEW_H;
    memset(&v, 0, sizeof v);
    v.dark = 1;
    v.known = 1;
    v.listed = 1;
    strcpy(v.address, "192.0.2.17");
    v.now = 1767283200;
    v.backup_at = v.now - 9000;
    strcpy(v.backup_to, "Living room PC");
    for (i = 0; i < 12; i++) {
        strcpy(games[i].name, names[i]);
        games[i].saved_at = v.now - 40000 * (i + 1);
        games[i].mark = i == 0 || i == 3 ? MARK_NEW : MARK_SAFE;
        if (i != 5) games[i].cover = (picture_t){cover((unsigned)i), 256, 256};
    }
    v.games = games;
    v.games_n = 12;

    page(out, "home", &v, 1, 0);
    w = v, w.dark = 0, w.selected = 4, w.background = 1;
    page(out, "home-light", &w, 1, 1.5f);
    w = v, w.dark = 0;
    page(out, "home-day", &w, 1, 0);
    w = v, w.node.devices = 1, w.sending = 1, w.rate = 11300000;
    strcpy(w.node.device, "Living room PC");
    strcpy(w.what, "The save of Mosswick Racers");
    games[1].busy = 1;
    page(out, "sending", &w, 2.3, 0);
    games[1].busy = 0;
    w.sending = 0, w.receiving = 1, w.got = 70, w.total = 100;
    strcpy(w.what, "/switch/a-folder-with-a-long-name");
    page(out, "receiving", &w, 2.3, 0);
    w = v, w.known = 0, w.backup_at = 0;
    page(out, "first", &w, 1, 0);
    w = v, w.node.pairing_open = 1;
    page(out, "pairing", &w, 1.2, 0);
    strcpy(w.node.asking, "Living room PC");
    w.node.code = 40718;
    page(out, "code", &w, 1, 0);
    w = v, w.restore.state = AVA1_RESTORE_ASKING, w.restore.puts = 150, w.restore.dels = 1, w.restore.save = 1;
    strcpy(w.restore.what, "Lantern Harbor (Sam)");
    strcpy(w.restore.version, "2025-12-30 14.20.05");
    page(out, "ask", &w, 1, 0);
    w.restore.state = AVA1_RESTORE_WORKING, w.restore.done = 61, w.restore.total = 151;
    page(out, "working", &w, 1, 0);
    w.restore.state = AVA1_RESTORE_DONE;
    page(out, "done", &w, 1, 0);
    w.restore.state = AVA1_RESTORE_FAILED;
    strcpy(w.restore.message, "The SD card is still busy with the files that just arrived. Nothing was changed: try again in a minute");
    page(out, "failed", &w, 1, 0);
    w = v, w.page = PAGE_THANKS;
    page(out, "thanks", &w, 24, 0);
    w = v, strcpy(w.trouble, "The SD card cannot be written: Read-only file system");
    page(out, "trouble", &w, 1, 0);
    w = v, w.games_n = 0, w.backup_at = 0, w.address[0] = 0, w.gave_up = 1;
    page(out, "empty", &w, 1, 0);
    view_closing(&c, 1);
    for (i = 0; i < 12; i++) free(games[i].cover.px);
    free(c.px);
    paint_end();
    puts("view ok");
    return 0;
}
