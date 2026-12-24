/* What the Switch's C library lacks or does differently, so that AVA1's POSIX code holds its promises
 * on the SD card. open, close, fsync and rename (and stat, lstat, opendir, readdir, closedir) are linked with -Wl,--wrap (see the Makefile). */
#ifndef NX_POSIX_H
#define NX_POSIX_H

/* Before anything else touches the SD card's state folder: finishes or undoes a file replacement that a
 * crash or a power cut interrupted. `state_dir` must exist. 0 or an errno. */
int nx_posix_init(const char *state_dir);

/* Paths in `folder` (under NS2_SAVES_DIR) lead to the mounted device `device`, for reading only. `i` is one of
 * NX_FOLDERS places. NULL: nothing new is opened there; the device must stay mounted until nx_posix_users is 0,
 * because the C library calls through a listing's device without looking whether it is still there. */
#define NX_FOLDERS 4
void nx_posix_folder(int i, const char *folder, const char *device);
unsigned nx_posix_users(int i);
/* What lstat left out in folder `i` since it was mounted, because its path is too long to open. */
unsigned nx_posix_too_deep(int i);

#endif
