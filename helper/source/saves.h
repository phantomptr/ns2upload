/* The console's game saves, read-only: listed, and each mounted as a folder that AVA1 can send. */
#ifndef SAVES_H
#define SAVES_H

#include <stddef.h>
#include <stdint.h>

/* The calls save.list, save.open and save.close (schema/ns2.toml): an AVA1 status and the reply body, or a
 * sentence in it when the status is an error. -1: not one of them. */
int saves_rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len);
/* A game cannot be relied on to start while its save is held open: nobody connected, nothing open. */
void saves_close_all(void);
/* The same for those opened until now: `upto` is what saves_opened() said. */
unsigned saves_opened(void);
void saves_close_until(unsigned upto);
/* Called all the time by the plugin: closes a save from which nobody has read for IDLE_S. A computer may stay
 * connected for days, and the one that opened it may have been cut off. */
void saves_close_idle(void);
/* The saves that are open, at most `max`; how many. None when that takes a while to find out. */
int saves_open_now(uint64_t *ids, int max);
/* 0: something is still being read in one; asked again later, it may have ended. */
int saves_all_closed(void);

/* Mounts a save for writing, as `dev`. `journal`: how much one commit may hold. 0, or -1 with why. */
int saves_mount_rw(uint64_t id, const char *dev, uint64_t *journal, char *why, size_t cap);

#endif
