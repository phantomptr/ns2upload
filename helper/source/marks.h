/* Which state of each save the last backup has: a computer says it when a backup is finished (backup.done), and it is kept on the
 * card for the screen. Also game.cover, a game's picture (schema/ns2.toml). */
#ifndef MARKS_H
#define MARKS_H

#include <stddef.h>
#include <stdint.h>
#include <time.h>

typedef struct {
    uint64_t save_id, commit;
} saved_t;
typedef struct {
    time_t at; /* 0: no backup that is known of */
    char to[64];
    saved_t *saves;
    uint32_t n;
} marks_t;

int marks_rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len); /* -1: not one of them */
void marks_load(marks_t *m);
void marks_free(marks_t *m);
unsigned marks_age(void); /* changes with every backup.done */
/* The picture of a game, malloc'd; NULL: it has none. */
uint8_t *marks_cover(uint64_t title_id, size_t *len);

#endif
