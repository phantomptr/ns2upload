/* NS2Upload's helper for the Switch 2, a homebrew program (.nro): the screen and the program's life. */
#include <arpa/inet.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <unistd.h>

#include "node.h"

/* Every thread waiting in a socket call holds one session; past this many the next call waits for one
 * (measured: helper/probe). An upload with N lanes needs up to 2N + 3 (AVA1). */
#define BSD_SESSIONS 16

static int sockets_start(void) {
    SocketInitConfig c = *socketGetDefaultInitConfig();
    c.num_bsd_sessions = BSD_SESSIONS;
    c.tcp_rx_buf_size = 256u << 10;
    c.tcp_rx_buf_max_size = 1u << 20;
    c.tcp_tx_buf_size = 128u << 10;
    c.tcp_tx_buf_max_size = 1u << 20;
    c.sb_efficiency = 8;
    return R_SUCCEEDED(socketInitialize(&c));
}

static void draw(const char *trouble) {
    static char tail[NODE_LOG_LINES][NODE_LOG_COLS];
    struct in_addr ip = {.s_addr = (in_addr_t)gethostid()};
    node_state_t s;
    int i;
    printf("\x1b[1;1H\x1b[36;1mNS2Upload\x1b[0m helper " NODE_VERSION "\x1b[K\n\x1b[K\n");
    if (trouble) {
        printf("\x1b[31;1m%s\x1b[0m\x1b[K\n\x1b[K\n+ Close\x1b[K\n\x1b[J", trouble);
        consoleUpdate(NULL);
        return;
    }
    node_state(&s);
    if (ip.s_addr == htonl(INADDR_LOOPBACK) || ip.s_addr == 0) printf("Not connected to a network\x1b[K\n");
    else printf("Address    \x1b[1m%s\x1b[0m  port %d\x1b[K\n", inet_ntoa(ip), NODE_PORT);
    if (s.devices > 0) printf("Connected  \x1b[32;1m%s\x1b[0m%s\x1b[K\n", s.device, s.devices > 1 ? " and others" : "");
    else printf("Connected  nobody\x1b[K\n");
    if (s.asking[0]) printf("Pairing    %s wants to connect. Code: \x1b[33;1m%06u\x1b[0m\x1b[K\n", s.asking, (unsigned)s.code);
    else printf("Pairing    %s\x1b[K\n", s.pairing_open ? "open, connect from your computer now" : "closed");
    printf("\x1b[K\nY Pair a device    + Close\x1b[K\n\x1b[K\n");
    log_tail(tail);
    for (i = 0; i < NODE_LOG_LINES; i++) printf("\x1b[37;2m%.78s\x1b[0m\x1b[K\n", tail[i]);
    consoleUpdate(NULL);
}

int main(void) {
    PadState pad;
    char trouble[200] = "";
    unsigned tick = 0;
    int left;
    consoleInit(NULL);
    log_start();
    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    padInitializeDefault(&pad);
    appletSetAutoSleepDisabled(true); /* asleep, the console drops the network */
    appletSetFocusHandlingMode(AppletFocusHandlingMode_NoSuspend); /* keep going behind the HOME menu */
    if (!sockets_start()) snprintf(trouble, sizeof trouble, "The network service did not start");
    else (void)node_start(trouble, sizeof trouble);

    while (appletMainLoop()) {
        u64 down;
        padUpdate(&pad);
        down = padGetButtonsDown(&pad);
        if (down & HidNpadButton_Plus) break;
        if ((down & HidNpadButton_Y) && !trouble[0]) node_open_pairing();
        if (tick % 15 == 0) draw(trouble[0] ? trouble : NULL);
        if (++tick % 60 == 0) log_flush();
        svcSleepThread(16000000);
    }

    printf("\x1b[2J\x1b[1;1HClosing...\n");
    consoleUpdate(NULL);
    left = node_stop();
    fprintf(stderr, "[node] closed, %d connections left\n", left);
    log_flush();
    socketExit();
    consoleExit(NULL);
    return 0;
}
