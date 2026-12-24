/* The helper as a kaiHEN plugin, which answers without anything being open: where it is on the card, and what the
 * program does with it (background.c). The plugin itself is helper/plugin/main.c. */
#ifndef BACKGROUND_H
#define BACKGROUND_H

#include "policy.h"

#define BG_NAME "ns2upload"
#define BG_DIR "/kaihen/plugins/" BG_NAME
#define BG_NSO BG_DIR "/" BG_NAME ".nso"
/* kaiHEN's own mark for "not at start-up". */
#define BG_MANUAL BG_DIR "/flags/manual.flag"
/* Switched on, and has not yet run well for BG_PROVEN_S: BG_MANUAL is there too, and the plugin removes both. */
#define BG_TRIAL NS2_STATE_DIR "/background.trial"
/* The first is there while the plugin is in its first BG_PROVEN_S. Found at its start, it means that the last one ended
 * badly soon after its own, perhaps with the whole console, or only that somebody restarted the console just then: it
 * runs once more, and the second is there. Found that one too, it switches itself off. (A crash ends only the plugin:
 * tried on a Switch 2. Its crash.c is not called there.) */
#define BG_GUARD NS2_STATE_DIR "/background.guard"
#define BG_GUARD_2 NS2_STATE_DIR "/background.guard2"
/* It did, and nobody has been told yet. */
#define BG_GAVE_UP NS2_STATE_DIR "/background.off"
#define BG_PROVEN_S 60

typedef enum {
    BG_UNKNOWN, /* this kaiHEN cannot start a plugin, or did not answer */
    BG_OFF,
    BG_ON,
} bg_state_t;

/* Before the node starts: ends a running plugin, which has the port and the files, and brings its file up to date. */
void background_take_over(void);
bg_state_t background_state(void);
int background_gave_up(void); /* 1: switched itself off, see BG_GUARD */
void background_switch(int on);
/* After the node has ended: the plugin runs from here on, when it is switched on. */
void background_hand_over(void);

#endif
