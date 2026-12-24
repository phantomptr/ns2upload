/* The AVA1 node: transfers and calls from paired devices, on TCP 9140. */
#ifndef NODE_H
#define NODE_H

#include <stddef.h>
#include <stdint.h>

#define NODE_PORT 9140
#define NODE_VERSION "0.0.1"
#define NODE_LOG_LINES 18
#define NODE_LOG_COLS 100

typedef struct {
    int devices;            /* paired devices connected now */
    char device[64];        /* the first one's name */
    int pairing_open;
    char asking[64];        /* a device waiting to be paired, with this code; empty: none */
    uint32_t code;
} node_state_t;

/* The plugin (plugin/main.c) calls it first: nobody can press a button here. `game` says which one is open. */
void node_in_background(uint64_t (*game)(void));
/* 0, or -1 with why. */
int node_start(char *why, size_t cap);
/* Ends every connection and thread: one left behind crashes the next homebrew. Call it until it is 1. */
int node_stop(void);
const char *node_stop_step(void); /* what it is waiting for */
void node_state(node_state_t *out);
void node_open_pairing(void);

/* stderr goes to a ring in memory (for the screen) and, each time log_flush runs, to NS2_LOG_FILE, which
 * is closed in between so that it can be downloaded. */
void log_start(void);
void log_flush(void);
void log_tail(char out[NODE_LOG_LINES][NODE_LOG_COLS]);

/* crash.c makes this file as well when the program crashes, and then ends it quietly; NULL: neither. */
extern const char *crash_mark;

#endif
