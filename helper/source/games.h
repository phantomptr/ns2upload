/* The games with saves on this console, for the screen: names, covers, and whether the last backup has what they saved. Read by a
 * thread of its own. */
#ifndef GAMES_H
#define GAMES_H

#include "marks.h"
#include "view.h"

#define GAMES_MAX 400

void games_start(void);
/* Ends the thread and frees the covers. */
void games_stop(void);
/* `quiet`: nothing is being copied, so it may look at the saves again. Returns how many; `listed`: they have been read once.
 * `marks` gets the last backup; its list of saves is not in it. */
int games_get(game_t out[GAMES_MAX], int quiet, int *listed, marks_t *marks);
/* The name of the game a save belongs to. */
void games_of_save(uint64_t save_id, char *out, size_t cap);

#endif
