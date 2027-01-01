/* Draws into a picture in memory: shapes with smooth edges, letters, pictures. Knows nothing of the console. */
#ifndef PAINT_H
#define PAINT_H

#include <stddef.h>
#include <stdint.h>

typedef uint32_t color_t; /* 0xAABBGGRR: red is the first byte in memory */
#define RGB(hex) ((color_t)(0xff000000u | ((hex) & 0xff) << 16 | ((hex) & 0xff00) | ((hex) >> 16 & 0xff)))
color_t paint_fade(color_t c, float a); /* the same colour, `a` (0 to 1) as opaque */
color_t paint_mix(color_t a, color_t b, float t);

typedef struct {
    color_t *px;
    int w, h, stride; /* in pixels */
} canvas_t;

typedef struct {
    color_t *px; /* opaque; NULL: no picture */
    int w, h;
} picture_t;

void paint_clear(canvas_t *c, color_t color);
void paint_box(canvas_t *c, float x, float y, float w, float h, float r, color_t color); /* `r`: of its corners */
void paint_frame(canvas_t *c, float x, float y, float w, float h, float r, float thick, color_t color);
void paint_dot(canvas_t *c, float x, float y, float r, color_t color);
void paint_picture(canvas_t *c, const picture_t *p, float x, float y, float w, float h, float r);

/* The fonts to look a letter up in, the first that has it. The data must stay. 0 when it is none that can be used. */
int paint_font(const void *data, size_t len);
/* `y` is the line the letters stand on. Returns where the text ends. A letter no font has is left out. */
float paint_text(canvas_t *c, float x, float y, float size, color_t color, const char *s);
float paint_width(float size, const char *s);
/* As much of it as fits, with an ellipsis. */
float paint_fit(canvas_t *c, float x, float y, float size, float w, color_t color, const char *s);
/* Broken into lines of at most `w`, `lead` apart. Returns the last line's `y`. */
float paint_lines(canvas_t *c, float x, float y, float size, float w, float lead, int max, color_t color, const char *s);
/* The first letter of `s` that can be drawn, as text of its own. */
void paint_initial(const char *s, char out[8]);
void paint_end(void);

#endif
