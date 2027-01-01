/* NS2Upload's helper for the Switch 2, a homebrew program (.nro): the screen and the program's life. */
#include <arpa/inet.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <unistd.h>

#include "ava1_ns2_gen.h"
#include "ava1_thread.h"
#include "background.h"
#include "games.h"
#include "node.h"
#include "nx_threads.h"
#include "policy.h"
#include "restore.h"
#include "screen.h"

/* Every thread waiting in a socket call holds one session; past this many the next call waits for one
 * (measured: helper/probe). An upload with N lanes needs up to 2N + 3 (AVA1). */
#define BSD_SESSIONS 16
#define STUCK_S 20
#define LOOK_MS 250  /* how often it asks itself what there is to show */
#define MOVE_MS 30   /* between two pictures of something that moves */
#define READ_MS 600  /* a question has been on the TV for this long before a button answers it */
#define SEEN_LEFT 5.f /* covers that fit to the left of the chosen one before they move */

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

/* The same as text, when the console gives no picture. */
static void draw_text(const char *trouble) {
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

/* ---- the picture ---- */

static view_t g_view;
static game_t g_games[GAMES_MAX];
static float g_scroll;

/* "The save of ...", or the path. */
static void say_what(const char *root, char *out, size_t cap) {
    size_t n = strlen(NS2_SAVES_DIR);
    unsigned long long id;
    char name[128];
    if (strncmp(root, NS2_RESTORE_DIR, strlen(NS2_RESTORE_DIR)) == 0) snprintf(out, cap, "What is to be put back");
    else if (!policy_is_save(root)) snprintf(out, cap, "%.199s", root);
    else if (sscanf(root + n, "/%llx", &id) == 1 && (games_of_save(id, name, sizeof name), name[0])) snprintf(out, cap, "The save of %s", name);
    else snprintf(out, cap, "A game's save");
}

/* Everything there is to show, into g_view. 1: something is another thing than before. */
static int look(const char *trouble) {
    static uint64_t known_at;
    static view_t was;
    static game_t had[GAMES_MAX];
    struct in_addr ip = {.s_addr = (in_addr_t)gethostid()};
    view_t *v = &g_view;
    node_traffic_t t;
    marks_t m;
    int changed;
    v->dark = screen_dark();
    snprintf(v->trouble, sizeof v->trouble, "%s", trouble);
    if (!trouble[0]) {
        if (ip.s_addr == htonl(INADDR_LOOPBACK) || ip.s_addr == 0) v->address[0] = 0;
        else snprintf(v->address, sizeof v->address, "%s", inet_ntoa(ip));
        node_state(&v->node);
        if (!known_at || ava1_mono_ms() - known_at > 2000) {
            v->known = node_known();
            known_at = ava1_mono_ms();
        }
        restore_view(&v->restore);
        if (v->restore.state != AVA1_RESTORE_DONE && v->restore.state != AVA1_RESTORE_FAILED) v->restore_seen = 0;
        if (v->restore.state == AVA1_RESTORE_ASKING || v->restore.state == AVA1_RESTORE_WORKING || v->node.pairing_open) v->page = PAGE_HOME;
        v->background = background_state() == BG_UNKNOWN ? -1 : background_state() == BG_ON;
        v->gave_up = background_gave_up();
        node_traffic(&t);
        v->sending = t.sending;
        v->receiving = t.receiving;
        v->rate = t.rate;
        v->got = t.got;
        v->total = t.total;
        say_what(t.root, v->what, sizeof v->what);
        v->games_n = games_get(g_games, !t.sending && !t.receiving, &v->listed, &m);
        v->games = g_games;
        if (v->selected >= v->games_n) v->selected = v->games_n ? v->games_n - 1 : 0;
        v->backup_at = m.at;
        snprintf(v->backup_to, sizeof v->backup_to, "%s", m.to);
        v->now = time(NULL);
        v->now -= v->now % 60; /* only days and minutes are shown */
    }
    if (!v->sending && !v->receiving) v->rate = 0; /* a ping is no news */
    changed = memcmp(&was, v, sizeof was) != 0 || memcmp(had, g_games, sizeof had) != 0;
    was = *v;
    memcpy(had, g_games, sizeof had);
    return changed;
}

/* The covers glide to where the chosen one is seen. 1: they moved. */
static int glide(void) {
    float to = g_scroll, d;
    if ((float)g_view.selected < to) to = (float)g_view.selected;
    if ((float)g_view.selected > to + SEEN_LEFT) to = (float)g_view.selected - SEEN_LEFT;
    d = to - g_scroll;
    if (d == 0) return 0;
    g_scroll = fabsf(d) < .01f ? to : g_scroll + d * .35f;
    return 1;
}

/* Left and right, also while they are held. */
static int steps(const PadState *pad) {
    static uint64_t next;
    const u64 left = HidNpadButton_AnyLeft, right = HidNpadButton_AnyRight, down = padGetButtonsDown(pad), held = padGetButtons(pad);
    const uint64_t now = ava1_mono_ms();
    if (down & (left | right)) next = now + 350;
    else if (!(held & (left | right)) || now < next) return 0;
    else next = now + 90;
    return held & left ? -1 : 1;
}

static void buttons(const PadState *pad, int picture, const char *trouble, int *dirty) {
    static uint64_t asked_at;
    const u64 down = padGetButtonsDown(pad);
    view_t *v = &g_view;
    int asking;
    if (!picture) {
        if (down & (HidNpadButton_X | HidNpadButton_B)) restore_answer((down & HidNpadButton_X) != 0);
    } else {
        asking = v->restore.state == AVA1_RESTORE_ASKING;
        if (!asking) asked_at = 0;
        else if (!asked_at) asked_at = ava1_mono_ms();
        if (asking) {
            if ((down & (HidNpadButton_X | HidNpadButton_B)) && ava1_mono_ms() - asked_at > READ_MS) restore_answer((down & HidNpadButton_X) != 0);
            return;
        }
        if (v->node.pairing_open || v->node.asking[0]) {
            if (down & HidNpadButton_B) node_close_pairing();
            return;
        }
        if (v->page == PAGE_THANKS) {
            if (down & (HidNpadButton_B | HidNpadButton_R)) v->page = PAGE_HOME, *dirty = 1;
            return;
        }
        if (down & HidNpadButton_B) v->restore_seen = 1, *dirty = 1;
        if ((down & HidNpadButton_R) && !trouble[0]) v->page = PAGE_THANKS, *dirty = 1;
        if (v->games_n) {
            int to = v->selected + steps(pad);
            if (to >= 0 && to < v->games_n && to != v->selected) v->selected = to, *dirty = 1;
        }
    }
    if ((down & HidNpadButton_Y) && !trouble[0]) node_open_pairing();
    if ((down & HidNpadButton_Minus) && !trouble[0] && !restore_busy()) background_switch(background_state() != BG_ON);
}

int main(void) {
    PadState pad;
    char trouble[200] = "";
    unsigned tick = 0;
    uint64_t looked = 0, painted = 0, began;
    int picture, dirty = 1;
    log_start();
    if (!(picture = screen_start())) consoleInit(NULL);
    padConfigureInput(8, HidNpadStyleSet_NpadStandard); /* whoever holds a controller, as in hbmenu */
    padInitializeAny(&pad);
    appletSetAutoSleepDisabled(true); /* asleep, the console drops the network */
    appletSetFocusHandlingMode(AppletFocusHandlingMode_NoSuspend); /* keep going behind the HOME menu */
    if (!picture) {
        printf("Starting...\n");
        consoleUpdate(NULL);
    }
    background_take_over();
    if (!sockets_start()) snprintf(trouble, sizeof trouble, "The network service did not start");
    else if (node_start(trouble, sizeof trouble) == 0 && picture) games_start();

    began = ava1_mono_ms();
    while (appletMainLoop()) {
        uint64_t now = ava1_mono_ms();
        padUpdate(&pad);
        if ((padGetButtonsDown(&pad) & HidNpadButton_Plus) && !restore_busy() && g_view.page == PAGE_HOME) break;
        buttons(&pad, picture, trouble, &dirty);
        if (!looked || now - looked >= LOOK_MS) {
            looked = now;
            if (picture) dirty |= look(trouble);
            else draw_text(trouble[0] ? trouble : NULL);
        }
        if (picture) dirty |= glide();
        if (picture && (dirty || (view_moves(&g_view) && now - painted >= MOVE_MS))) {
            painted = now;
            dirty = 0;
            screen_paint(&g_view, (double)(now - began) / 1000, g_scroll);
        }
        if (++tick % 60 == 0) {
            log_flush();
            nx_threads_reap();
        }
        svcSleepThread(16000000);
    }

    while (restore_busy()) svcSleepThread(50000000); /* the system asked us to close */
    if (picture) screen_closing();
    else {
        printf("\x1b[2J\x1b[1;1HClosing...\n");
        consoleUpdate(NULL);
    }
    games_stop();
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
    if (picture) screen_stop();
    else consoleExit(NULL);
    return 0;
}
