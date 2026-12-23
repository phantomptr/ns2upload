/* Which folders of the SD card a paired device's jobs may use. Pure; tested on the PC (helper/tests). */
#ifndef POLICY_H
#define POLICY_H

/* The helper's secret key, the devices it trusts, its journals and its log. Not under /switch, where
 * people upload to: AVA1 asks about a job's root only, never about each file under it, so a root that
 * CONTAINS a kept folder has to be refused as well. */
#define NS2_STATE_DIR "/config/ns2upload"
#define NS2_LOG_FILE NS2_STATE_DIR "/log.txt"

/* 1 = allowed. Paths are absolute from the SD card's root; names ignore case, as on the card. */
int policy_may_read(const char *path);
int policy_may_write(const char *path);

#endif
