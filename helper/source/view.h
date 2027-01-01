/* What the TV shows: every page as a picture of 1920 x 1080, made of plain data (tests/test_view.c draws them on the PC). */
#ifndef TV_VIEW_H
#define TV_VIEW_H

#include <time.h>

#include "node.h"
#include "paint.h"
#include "restore.h"

#define VIEW_W 1920
#define VIEW_H 1080

typedef enum { PAGE_HOME, PAGE_THANKS } page_t;
typedef enum { MARK_UNKNOWN, MARK_NEW, MARK_SAFE } mark_t; /* a game's saves: nobody said, some are newer than the last backup, all are in it */

typedef struct {
    char name[128];
    time_t saved_at; /* the latest of its saves; 0: not known */
    mark_t mark;
    int busy; /* one of its saves is being copied now */
    picture_t cover;
} game_t;

typedef struct {
    page_t page;
    int dark;
    char trouble[200]; /* it cannot work: only this is shown */
    char address[20];  /* empty: no network */
    node_state_t node;
    int known;         /* computers paired with this console; -1: cannot say */
    restore_view_t restore;
    int restore_seen;  /* how it ended has been put away with B */
    int background;    /* 0 off, 1 on, -1 this kaiHEN cannot */
    int gave_up;
    /* Transfers now. */
    int sending, receiving;
    char what[200];
    uint64_t rate, got, total; /* bytes a second; of what arrives: so much of so much, 0 when not known */
    /* The last backup. */
    time_t backup_at, now;
    char backup_to[64];
    int listed; /* the saves have been read */
    int games_n, selected;
    const game_t *games;
} view_t;

/* `t`: seconds, for what moves. `scroll`: the covers' place, in covers, moving towards `selected`. */
void view_paint(canvas_t *c, const view_t *v, double t, float scroll);
void view_closing(canvas_t *c, int dark);
/* Does something move on it? Then it has to be painted again and again. */
int view_moves(const view_t *v);

#endif
