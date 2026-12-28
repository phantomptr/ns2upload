/* NS2Upload's helper for the Switch 2, a homebrew program (.nro): the screen and the program's life. */
#include <arpa/inet.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <unistd.h>

#include "ava1_ns2_gen.h"
#include "background.h"
#include "node.h"
#include "nx_threads.h"
#include "restore.h"

/* Every thread waiting in a socket call holds one session; past this many the next call waits for one
 * (measured: helper/probe). An upload with N lanes needs up to 2N + 3 (AVA1). */
#define BSD_SESSIONS 16
#define STUCK_S 20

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
    restore_view_t r;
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
    restore_view(&r);
    if (r.state == AVA1_RESTORE_ASKING) {
        printf("\x1b[K\n\x1b[33;1mPut back %s\x1b[0m\x1b[K\n  from the backup of %s\x1b[K\n", r.what, r.version);
        printf("  %u files to write, %u to delete%s.\x1b[K\n", (unsigned)r.puts, (unsigned)r.dels, r.save ? " in this save" : " on the SD card");
        printf("  The computer has just backed up what is there now.\x1b[K\n\x1b[K\n");
        printf("  \x1b[32;1mX Put it back\x1b[0m    \x1b[31;1mB No\x1b[0m\x1b[K\n\x1b[J");
        consoleUpdate(NULL);
        return;
    }
    if (r.state == AVA1_RESTORE_WORKING)
        printf("\x1b[K\n\x1b[33;1mPutting back %s: %u of %u. Do not switch the console off.\x1b[0m\x1b[K\n", r.what, (unsigned)r.done, (unsigned)r.total);
    else if (r.state == AVA1_RESTORE_DONE) printf("\x1b[K\n\x1b[32;1m%s is back\x1b[0m\x1b[K\n", r.what);
    else if (r.state == AVA1_RESTORE_FAILED) printf("\x1b[K\n\x1b[31;1mNothing was put back. %s\x1b[0m\x1b[K\n", r.message);
    if (background_state() != BG_UNKNOWN) {
        int on = background_state() == BG_ON;
        printf("Background %s\x1b[K\n", on ? "\x1b[32;1mon\x1b[0m, your computer can back up without NS2Upload being open" : "off, your computer can back up only while this is open");
        if (background_gave_up()) printf("           \x1b[33;1mIt switched itself off: it ended badly soon after its start.\x1b[0m\x1b[K\n");
    }
    printf("\x1b[K\nY Pair a device    ");
    if (background_state() != BG_UNKNOWN) printf("- Background %s    ", background_state() == BG_ON ? "off" : "on");
    printf("+ Close\x1b[K\n\x1b[K\n");
    log_tail(tail);
    for (i = 0; i < NODE_LOG_LINES; i++) printf("\x1b[37;2m%.78s\x1b[0m\x1b[K\n", tail[i]);
    printf("\x1b[J");
    consoleUpdate(NULL);
}

int main(void) {
    PadState pad;
    char trouble[200] = "";
    unsigned tick = 0;
    consoleInit(NULL);
    log_start();
    padConfigureInput(8, HidNpadStyleSet_NpadStandard); /* whoever holds a controller, as in hbmenu */
    padInitializeAny(&pad);
    appletSetAutoSleepDisabled(true); /* asleep, the console drops the network */
    appletSetFocusHandlingMode(AppletFocusHandlingMode_NoSuspend); /* keep going behind the HOME menu */
    printf("Starting...\n");
    consoleUpdate(NULL);
    background_take_over();
    if (!sockets_start()) snprintf(trouble, sizeof trouble, "The network service did not start");
    else (void)node_start(trouble, sizeof trouble);

    while (appletMainLoop()) {
        u64 down;
        padUpdate(&pad);
        down = padGetButtonsDown(&pad);
        if ((down & HidNpadButton_Plus) && !restore_busy()) break;
        if (down & (HidNpadButton_X | HidNpadButton_B)) restore_answer((down & HidNpadButton_X) != 0);
        if ((down & HidNpadButton_Y) && !trouble[0]) node_open_pairing();
        if ((down & HidNpadButton_Minus) && !restore_busy()) background_switch(background_state() != BG_ON);
        if (tick % 15 == 0) draw(trouble[0] ? trouble : NULL);
        if (++tick % 60 == 0) {
            log_flush();
            nx_threads_reap();
        }
        svcSleepThread(16000000);
    }

    while (restore_busy()) svcSleepThread(50000000); /* the system asked us to close */
    printf("\x1b[2J\x1b[1;1HClosing...\n");
    consoleUpdate(NULL);
    for (tick = 0; !node_stop(); tick++) {
        svcSleepThread(50000000);
        if (tick < 20 * STUCK_S) continue;
        /* Going back to hbmenu now would crash it. Ending the whole program goes to the HOME menu instead. */
        fprintf(stderr, "[node] closing is stuck at: %s\n", node_stop_step());
        nx_threads_where();
        log_flush();
        svcExitProcess();
    }
    fprintf(stderr, "[node] closed\n");
    log_flush();
    socketExit();
    background_hand_over();
    log_flush();
    consoleExit(NULL);
    return 0;
}
