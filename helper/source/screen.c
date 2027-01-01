#include "screen.h"

#include <stdio.h>
#include <switch.h>

static Framebuffer g_fb;
static int g_dark = 1;

int screen_dark(void) { return g_dark; }

int screen_start(void) {
    /* Letters are looked up in this order. */
    static const PlSharedFontType type[] = {PlSharedFontType_Standard, PlSharedFontType_ChineseSimplified, PlSharedFontType_ExtChineseSimplified,
                                            PlSharedFontType_ChineseTraditional, PlSharedFontType_KO};
    ColorSetId colors;
    PlFontData f;
    size_t i;
    int fonts = 0;
    Result rc = plInitialize(PlServiceType_User);
    if (R_FAILED(rc)) {
        fprintf(stderr, "[screen] no fonts: 0x%x\n", rc);
        return 0;
    }
    for (i = 0; i < sizeof type / sizeof *type; i++)
        if (R_SUCCEEDED(plGetSharedFontByType(&f, type[i]))) fonts += paint_font(f.address, f.size);
    if (!fonts) rc = 1;
    else if (R_SUCCEEDED(rc = framebufferCreate(&g_fb, nwindowGetDefault(), VIEW_W, VIEW_H, PIXEL_FORMAT_RGBA_8888, 2)) &&
             R_FAILED(rc = framebufferMakeLinear(&g_fb)))
        framebufferClose(&g_fb);
    if (R_FAILED(rc)) {
        fprintf(stderr, "[screen] no picture: 0x%x, %d fonts\n", rc, fonts);
        paint_end();
        plExit();
        return 0;
    }
    if (R_SUCCEEDED(setsysInitialize())) {
        if (R_SUCCEEDED(setsysGetColorSetId(&colors))) g_dark = colors != ColorSetId_Light;
        setsysExit();
    }
    return 1;
}

static canvas_t begin(void) {
    canvas_t c;
    u32 stride;
    c.px = framebufferBegin(&g_fb, &stride);
    c.w = VIEW_W;
    c.h = VIEW_H;
    c.stride = (int)(stride / sizeof *c.px);
    return c;
}
void screen_paint(const view_t *v, double t, float scroll) {
    canvas_t c = begin();
    view_paint(&c, v, t, scroll);
    framebufferEnd(&g_fb);
}
void screen_closing(void) {
    canvas_t c = begin();
    view_closing(&c, g_dark);
    framebufferEnd(&g_fb);
}

void screen_stop(void) {
    framebufferClose(&g_fb);
    paint_end();
    plExit();
}
