/* Puts a set of files in place, or leaves everything as it was: also when the power goes in the middle.
 * Plain POSIX, tested on the PC (helper/tests/test_swap.c).
 *
 * A work folder holds   new/plan, new/files/<n>   what to do, uploaded and verified before anything starts
 *                       old/<step>                what a step replaced or deleted
 *                       old/stamps                the new files' dates and sizes, to see who wrote to one later
 *                       doing                     there from the first change to the last; found at a start,
 *                                                 it means: undo
 * The plan is text, a line per step, in order. Paths start with "/" and are the card's, or the save's:
 *     ns2-restore 1
 *     save <16 hex digits>     only for a save: which one
 *     dir <path>               make this folder
 *     put <n> <path>           new/files/<n> goes here
 *     del <path>               delete this file
 *     rmdir <path>             delete this folder if it is empty; the deepest come first */
#ifndef SWAP_H
#define SWAP_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    char kind; /* 'm' dir, 'p' put, 'd' del, 'r' rmdir */
    unsigned file;
    const char *path;
} step_t;
typedef struct {
    char *text;
    step_t *step;
    uint32_t n, puts, dels;
    uint64_t save; /* 0: the card */
} plan_t;

/* Reads and checks new/plan. 0, or -1 with why. `allowed`: may a step on the card touch this path? */
int plan_load(plan_t *p, const char *work, int (*allowed)(const char *path), char *why, size_t cap);
void plan_free(plan_t *p);

typedef struct {
    const char *work;
    const char *prefix; /* "" for the card, "ns2rs:" for a save mounted as that device */
    /* For a save: makes what was written so far last; nothing is open for writing then. At most `journal` bytes
     * may be written between two of them. NULL for the card. */
    int (*commit)(void);
    uint64_t journal;
    uint32_t *done; /* counts the steps, for the screen */
} swap_t;

/* 0: done. -1: undone, nothing changed; why. -2: could not be undone now; the next start tries again. */
int swap_apply(const swap_t *s, const plan_t *p, char *why, size_t cap);
/* 1: work/doing is there. `save` gets what it is about. */
int swap_unfinished(const char *work, uint64_t *save);
int swap_undo(const swap_t *s, const plan_t *p);
/* The same at a start, when things may have been written to since: those are newer than what would come back, and
 * stay. 0: all undone. 1: undone but for such files on the card, or a save left as it is. -1: not now. */
int swap_recover(const swap_t *s, const plan_t *p);
/* There is nothing to undo any more. 0 or -1. */
int swap_forget(const char *work);
/* Deletes what a finished or refused restore leaves in the work folder. */
void swap_clean(const char *work);

#endif
