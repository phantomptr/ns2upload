#include "paint.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#define STBTT_STATIC
#define STB_TRUETYPE_IMPLEMENTATION
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#include "../third_party/stb/stb_truetype.h"
#pragma GCC diagnostic pop

#define FONTS 8
#define GLYPHS 2048 /* a power of 2 */

/* ---- colours and shapes ---------------------------------------------------------------------- */

static color_t blend(color_t under, color_t over, unsigned cover) {
    unsigned a = (over >> 24) * cover / 255, b = 255 - a;
    uint32_t rb = ((over & 0xff00ff) * a + (under & 0xff00ff) * b + 0x800080) >> 8 & 0xff00ff;
    uint32_t g = ((over & 0xff00) * a + (under & 0xff00) * b + 0x8000) >> 8 & 0xff00;
    if (a == 255) return over | 0xff000000u;
    return a ? 0xff000000u | rb | g : under;
}
color_t paint_fade(color_t c, float a) {
    a = a < 0 ? 0 : a > 1 ? 1 : a;
    return (c & 0xffffff) | (uint32_t)((float)(c >> 24) * a + .5f) << 24;
}
color_t paint_mix(color_t a, color_t b, float t) { return blend(a, b, (unsigned)((t < 0 ? 0 : t > 1 ? 1 : t) * 255)); }

void paint_clear(canvas_t *c, color_t color) {
    int x, y;
    for (y = 0; y < c->h; y++)
        for (x = 0; x < c->w; x++) c->px[y * c->stride + x] = color;
}

static float clamp01(float v) { return v < 0 ? 0 : v > 1 ? 1 : v; }

/* How much of the pixel around (x, y) is inside a box with round corners. */
static float inside(float x, float y, float cx, float cy, float hw, float hh, float r) {
    float dx = fabsf(x - cx) - hw + r, dy = fabsf(y - cy) - hh + r;
    float ox = dx > 0 ? dx : 0, oy = dy > 0 ? dy : 0, in = dx > dy ? dx : dy;
    return clamp01(.5f - (sqrtf(ox * ox + oy * oy) + (in < 0 ? in : 0) - r));
}

typedef struct {
    int x0, y0, x1, y1;
} area_t;
static area_t area(const canvas_t *c, float x, float y, float w, float h) {
    area_t a = {(int)floorf(x - 1), (int)floorf(y - 1), (int)ceilf(x + w + 1), (int)ceilf(y + h + 1)};
    if (a.x0 < 0) a.x0 = 0;
    if (a.y0 < 0) a.y0 = 0;
    if (a.x1 > c->w) a.x1 = c->w;
    if (a.y1 > c->h) a.y1 = c->h;
    return a;
}

void paint_box(canvas_t *c, float x, float y, float w, float h, float r, color_t color) {
    area_t a = area(c, x, y, w, h);
    int i, j;
    if (w <= 0 || h <= 0) return;
    if (r > w / 2) r = w / 2;
    if (r > h / 2) r = h / 2;
    for (j = a.y0; j < a.y1; j++) {
        color_t *row = c->px + j * c->stride;
        int whole = (float)j >= y + r + 1 && (float)j + 1 <= y + h - r - 1; /* no corner in this line */
        for (i = a.x0; i < a.x1; i++) {
            if (whole && (float)i >= x + 1 && (float)i + 1 <= x + w - 1) row[i] = blend(row[i], color, 255);
            else row[i] = blend(row[i], color, (unsigned)(inside((float)i + .5f, (float)j + .5f, x + w / 2, y + h / 2, w / 2, h / 2, r) * 255 + .5f));
        }
    }
}
void paint_dot(canvas_t *c, float x, float y, float r, color_t color) { paint_box(c, x - r, y - r, 2 * r, 2 * r, r, color); }

void paint_frame(canvas_t *c, float x, float y, float w, float h, float r, float thick, color_t color) {
    area_t a = area(c, x, y, w, h);
    int i, j;
    for (j = a.y0; j < a.y1; j++)
        for (i = a.x0; i < a.x1; i++) {
            float px = (float)i + .5f, py = (float)j + .5f, out, in;
            if (px > x + r + thick && px < x + w - r - thick && py > y + thick + 1 && py < y + h - thick - 1) {
                i = (int)(x + w - r - thick); /* over the empty middle */
                continue;
            }
            out = inside(px, py, x + w / 2, y + h / 2, w / 2, h / 2, r);
            in = inside(px, py, x + w / 2, y + h / 2, w / 2 - thick, h / 2 - thick, r > thick ? r - thick : 0);
            if (out > in) c->px[j * c->stride + i] = blend(c->px[j * c->stride + i], color, (unsigned)((out - in) * 255 + .5f));
        }
}

/* Between the four pixels around a place, in 1/256. */
static color_t sample(const picture_t *p, int fx, int fy) {
    int x = fx >> 8, y = fy >> 8, x1 = x + 1 < p->w ? x + 1 : x, y1 = y + 1 < p->h ? y + 1 : y;
    color_t a = paint_mix(p->px[y * p->w + x], p->px[y * p->w + x1], (float)(fx & 255) / 256);
    color_t b = paint_mix(p->px[y1 * p->w + x], p->px[y1 * p->w + x1], (float)(fx & 255) / 256);
    return paint_mix(a, b, (float)(fy & 255) / 256);
}

void paint_picture(canvas_t *c, const picture_t *p, float x, float y, float w, float h, float r) {
    area_t a = area(c, x, y, w, h);
    int i, j;
    for (j = a.y0; j < a.y1; j++)
        for (i = a.x0; i < a.x1; i++) {
            float px = (float)i + .5f, py = (float)j + .5f, in = inside(px, py, x + w / 2, y + h / 2, w / 2, h / 2, r);
            int fx, fy;
            if (in <= 0) continue;
            fx = (int)((px - x) / w * (float)p->w * 256 - 128);
            fy = (int)((py - y) / h * (float)p->h * 256 - 128);
            fx = fx < 0 ? 0 : fx > (p->w << 8) - 1 ? (p->w << 8) - 1 : fx;
            fy = fy < 0 ? 0 : fy > (p->h << 8) - 1 ? (p->h << 8) - 1 : fy;
            c->px[j * c->stride + i] = blend(c->px[j * c->stride + i], sample(p, fx, fy), (unsigned)(in * 255 + .5f));
        }
}

/* ---- letters --------------------------------------------------------------------------------- */

typedef struct {
    uint32_t cp;
    uint16_t size; /* in quarters of a pixel; 0: free */
    int8_t font;   /* -1: nobody has it */
    int x, y, w, h;
    float advance;
    uint8_t *a;
} glyph_t;

static stbtt_fontinfo g_font[FONTS];
static int g_fonts;
static glyph_t g_glyph[GLYPHS];
static int g_glyphs;

int paint_font(const void *data, size_t len) {
    int at;
    if (g_fonts == FONTS || len < 12 || (at = stbtt_GetFontOffsetForIndex(data, 0)) < 0) return 0;
    if (!stbtt_InitFont(&g_font[g_fonts], data, at)) return 0;
    g_fonts++;
    return 1;
}

static void forget_glyphs(void) {
    int i;
    for (i = 0; i < GLYPHS; i++) free(g_glyph[i].a);
    memset(g_glyph, 0, sizeof g_glyph);
    g_glyphs = 0;
}
void paint_end(void) {
    forget_glyphs();
    g_fonts = 0;
}

static const glyph_t *glyph(uint32_t cp, float size) {
    uint16_t q = (uint16_t)(size * 4 + .5f);
    uint32_t i = (cp * 2654435761u ^ q * 40503u) >> 7 & (GLYPHS - 1);
    glyph_t *g;
    int k = 0, f, adv, lsb, x1, y1;
    float scale;
    while (g_glyph[i].size && (g_glyph[i].cp != cp || g_glyph[i].size != q)) i = (i + 1) & (GLYPHS - 1);
    g = &g_glyph[i];
    if (g->size) return g;
    if (g_glyphs > GLYPHS * 3 / 4) {
        forget_glyphs();
        return glyph(cp, size);
    }
    g_glyphs++;
    g->cp = cp;
    g->size = q;
    g->font = -1;
    for (f = 0; f < g_fonts && !(k = stbtt_FindGlyphIndex(&g_font[f], (int)cp)); f++) {}
    if (!k) return g;
    g->font = (int8_t)f;
    scale = stbtt_ScaleForMappingEmToPixels(&g_font[f], size);
    stbtt_GetGlyphHMetrics(&g_font[f], k, &adv, &lsb);
    g->advance = (float)adv * scale;
    stbtt_GetGlyphBitmapBox(&g_font[f], k, scale, scale, &g->x, &g->y, &x1, &y1);
    g->w = x1 - g->x;
    g->h = y1 - g->y;
    if (g->w > 0 && g->h > 0 && (g->a = malloc((size_t)g->w * (size_t)g->h)))
        stbtt_MakeGlyphBitmap(&g_font[f], g->a, g->w, g->h, g->w, scale, scale, k);
    return g;
}

/* The next letter of UTF-8 text; what is none counts as a space. 0 at the end. */
static uint32_t next(const char **s) {
    const unsigned char *p = (const unsigned char *)*s;
    uint32_t cp = *p;
    int more = cp >= 0xf0 ? 3 : cp >= 0xe0 ? 2 : cp >= 0xc0 ? 1 : 0, i;
    if (!cp) return 0;
    if (cp >= 0x80) cp = more ? cp & (0x3fu >> more) : ' ';
    for (i = 1; i <= more; i++) {
        if ((p[i] & 0xc0) != 0x80) {
            *s += i;
            return ' ';
        }
        cp = cp << 6 | (p[i] & 0x3f);
    }
    *s += more + 1;
    return cp < 32 ? ' ' : cp;
}

static float text(canvas_t *c, float x, float y, float size, color_t color, const char *s, const char *end) {
    uint32_t cp;
    while (s < end && (cp = next(&s))) {
        const glyph_t *g = glyph(cp, size);
        int i, j, gx = (int)(x + .5f) + g->x, gy = (int)(y + .5f) + g->y;
        if (g->font < 0) continue;
        for (j = gy < 0 ? -gy : 0; c && g->a && j < g->h && gy + j < c->h; j++)
            for (i = gx < 0 ? -gx : 0; i < g->w && gx + i < c->w; i++)
                if (g->a[j * g->w + i]) {
                    color_t *p = &c->px[(gy + j) * c->stride + gx + i];
                    *p = blend(*p, color, g->a[j * g->w + i]);
                }
        x += g->advance;
    }
    return x;
}
float paint_text(canvas_t *c, float x, float y, float size, color_t color, const char *s) { return text(c, x, y, size, color, s, s + strlen(s)); }
float paint_width(float size, const char *s) { return text(NULL, 0, 0, size, 0, s, s + strlen(s)); }

float paint_fit(canvas_t *c, float x, float y, float size, float w, color_t color, const char *s) {
    const char *at = s, *fits = s;
    float dots;
    if (paint_width(size, s) <= w) return paint_text(c, x, y, size, color, s);
    dots = paint_width(size, "...");
    while (next(&at) && text(NULL, 0, 0, size, 0, s, at) + dots <= w) fits = at;
    while (fits > s && fits[-1] == ' ') fits--;
    return paint_text(c, text(c, x, y, size, color, s, fits), y, size, color, "...");
}

float paint_lines(canvas_t *c, float x, float y, float size, float w, float lead, int max, color_t color, const char *s) {
    for (;; y += lead) {
        const char *at = s, *cut = NULL, *last = s;
        while (*at == ' ') last = s = ++at;
        if (--max == 0) {
            paint_fit(c, x, y, size, w, color, s);
            return y;
        }
        while (next(&at) && text(NULL, 0, 0, size, 0, s, at) <= w) {
            last = at;
            if (*at == ' ' || !*at) cut = at;
        }
        if (!*last) cut = last;
        if (!cut) cut = last > s ? last : at; /* one long word, or text without spaces */
        text(c, x, y, size, color, s, cut);
        for (s = cut; *s == ' '; s++) {}
        if (!*s) return y;
    }
}

void paint_initial(const char *s, char out[8]) {
    const char *from = s;
    uint32_t cp;
    out[0] = 0;
    while ((cp = next(&s))) {
        if (cp != ' ' && glyph(cp, 24)->font >= 0 && (size_t)(s - from) < 8) {
            memcpy(out, from, (size_t)(s - from));
            out[s - from] = 0;
            return;
        }
        from = s;
    }
}
