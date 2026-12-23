/* Just enough of libnx for nx_posix.c on the PC; test_nx_posix.c plays the SD card. */
#pragma once
#include <stdint.h>
typedef uint32_t Result;
#define R_SUCCEEDED(rc) ((rc) == 0)
Result fsdevCommitDevice(const char *name);
Result fsdevGetLastResult(void);
/* The console's own stat, as nx_posix.c reaches it behind its wrapper. */
struct stat;
int card_stat(const char *p, struct stat *st);
int card_lstat(const char *p, struct stat *st);
#define __real_stat_nx card_stat
#define __real_lstat_nx card_lstat
