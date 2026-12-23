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

/* 0, or -1 with why. */
int node_start(char *why, size_t cap);
/* Ends every connection and waits for their threads: a thread left behind crashes the next homebrew.
 * 0, or how many connections were still open after 20 s. */
int node_stop(void);
void node_state(node_state_t *out);
void node_open_pairing(void);

/* stderr goes to a ring in memory (for the screen) and, each time log_flush runs, to NS2_LOG_FILE, which
 * is closed in between so that it can be downloaded. */
void log_start(void);
void log_flush(void);
void log_tail(char out[NODE_LOG_LINES][NODE_LOG_COLS]);

#endif
