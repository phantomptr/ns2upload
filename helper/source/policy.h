/* Which folders of the SD card a paired device's jobs may use. Pure; tested on the PC (helper/tests). */
#ifndef POLICY_H
#define POLICY_H

/* The helper's secret key, the devices it trusts, its journals and its log. Not under /switch, where
 * people upload to: AVA1 asks about a job's root only, never about each file under it, so a root that
 * CONTAINS a kept folder has to be refused as well. */
#define NS2_STATE_DIR "/config/ns2upload"
#define NS2_LOG_FILE NS2_STATE_DIR "/log.txt"
/* Not on the card: /.ns2-saves/<save id> is a mounted save, read-only (saves.c, nx_posix.c). */
#define NS2_SAVES_DIR "/.ns2-saves"

/* Where a restore is uploaded to, the one place in there that a device may write (restore.c). */
#define NS2_RESTORE_DIR NS2_STATE_DIR "/restore/new"

/* 1 = allowed. Paths are absolute from the SD card's root; names ignore case, as on the card. */
int policy_may_read(const char *path);
int policy_may_write(const char *path);
int policy_may_restore(const char *path); /* agreed to with a button on the console: /kaihen as well */
int policy_is_state_dir(const char *path); /* that folder itself, not what is in it */
int policy_is_save(const char *path);

#endif
