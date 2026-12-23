/* What the Switch's C library lacks or does differently, so that AVA1's POSIX code holds its promises
 * on the SD card. open, close, fsync and rename are linked with -Wl,--wrap (see the Makefile). */
#ifndef NX_POSIX_H
#define NX_POSIX_H

/* Before anything else touches the SD card's state folder: finishes or undoes a file replacement that a
 * crash or a power cut interrupted. `state_dir` must exist. 0 or an errno. */
int nx_posix_init(const char *state_dir);

#endif
