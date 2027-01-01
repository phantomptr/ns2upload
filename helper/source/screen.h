/* The picture on the TV: the console's own font, colours and frame buffer under view.c. */
#ifndef SCREEN_H
#define SCREEN_H

#include "view.h"

/* 0: no picture can be shown here; then main.c writes text instead. */
int screen_start(void);
int screen_dark(void);
void screen_paint(const view_t *v, double t, float scroll);
void screen_closing(void);
void screen_stop(void);

#endif
