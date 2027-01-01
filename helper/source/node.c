#include "node.h"

#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <time.h>

#include "ava1_data.h"
#include "ava1_events.h"
#include "ava1_frame.h"
#include "ava1_gen.h"
#include "ava1_ns2_gen.h"
#include "ava1_server.h"
#include "ava1_store.h"
#include "ava1_thread.h"
#include "ava1_wire.h"
#include "card.h"
#include "marks.h"
#include "nx_posix.h"
#include "nx_threads.h"
#include "policy.h"
#include "restore.h"
#include "saves.h"

#define PAIRING_S 120

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_asking[64];
static uint32_t g_code;
static u64 g_asked_at;
static char g_firmware[24];
static int g_started;
static uint64_t (*g_game)(void); /* set: in the background */
void node_in_background(uint64_t (*game)(void)) { g_game = game; }

static int may_read(const char *abs, int unsafe_read) {
    (void)unsafe_read; /* no path is worth an exception yet */
    return policy_may_read(abs);
}
static int same_device(const char *a, const char *b) {
    (void)a;
    (void)b;
    return 1; /* only the SD card is mounted */
}

static void on_pair_request(const char *peer, uint32_t code) {
    pthread_mutex_lock(&g_mu);
    snprintf(g_asking, sizeof g_asking, "%s", *peer ? peer : "A device");
    g_code = code;
    g_asked_at = armGetSystemTick();
    pthread_mutex_unlock(&g_mu);
    fprintf(stderr, "[node] a device asks to pair\n"); /* never the code: the log can be downloaded */
}
static void on_log(const char *msg) { fprintf(stderr, "[ava1] %s\n", msg); }
static void on_end(const ava1_end_t *e) {
    char line[320];
    ava1_end_format(e, line, sizeof line);
    fprintf(stderr, "[end] %s\n", line);
}

/* AVA1 lets go of transfers that have ended about once a second. A backup is one short transfer after the other, each
 * with half a dozen threads and their stacks, and the plugin has not the memory for a second's worth of them. */
typedef struct {
    uint8_t id[AVA1_MAX_JOBS][16];
    int n;
} ended_t;
static void note_ended(ava1_job_t *j, void *ctx) {
    ended_t *e = ctx;
    if (j->concluded_ms && e->n < AVA1_MAX_JOBS) memcpy(e->id[e->n++], j->id, 16);
}
static void free_ended(void) {
    ended_t e;
    ava1_job_t *j;
    e.n = 0;
    ava1_job_foreach(note_ended, &e);
    while (e.n-- > 0)
        if ((j = ava1_job_find(e.id[e.n])) != NULL && ava1_job_retire_ended(j) != 0) ava1_job_put(j);
    if (ava1_frame_pool_outstanding() == 0) ava1_frame_pool_trim(); /* the buffers it keeps for the next upload, 4 MiB each */
}

static int mode(uint8_t *out, size_t cap, size_t *out_len) {
    ava1_helper_mode_t m;
    ava1_w_t w;
    memset(&m, 0, sizeof m);
    m.background = g_game != NULL;
    m.game = g_game ? g_game() : 0;
    ava1_w_init(&w, out, cap);
    if (ava1_helper_mode_encode(&m, &w) != 0) return AVA1_ERR_INTERNAL;
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

#define STR(field, text) (ni.field = (const uint8_t *)(text), ni.field##_len = (uint32_t)strlen(text))
static int rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_node_info_t ni;
    ava1_w_t w;
    int rc;
    if (g_game) free_ended();
    if (method == AVA1_METHOD_HELPER_MODE) return mode(out, cap, out_len);
    if (g_game && (method == AVA1_METHOD_RESTORE_BEGIN || method == AVA1_METHOD_RESTORE_ASK)) {
        ava1_rpc_msg(out, cap, out_len, "Open NS2Upload on the console first: putting something back needs a button there");
        return AVA1_ERR_BUSY;
    }
    rc = ava1_data_rpc(method, body, len, out, cap, out_len);
    if (rc == -1) rc = card_rpc(method, out, cap, out_len);
    if (rc == -1) rc = restore_rpc(method, body, len, out, cap, out_len);
    if (rc == -1) rc = marks_rpc(method, body, len, out, cap, out_len);
    if (rc == -1) rc = saves_rpc(method, body, len, out, cap, out_len);
    if (rc != -1) return rc;
    if (method != AVA1_METHOD_NODE_INFO) return AVA1_ERR_UNKNOWN_METHOD;
    memset(&ni, 0, sizeof ni);
    STR(version, NODE_VERSION);
    STR(platform, "switch2");
    STR(name, "Switch 2");
    ni.has_firmware = 1;
    STR(firmware, g_firmware);
    ava1_w_init(&w, out, cap);
    if (ava1_node_info_encode(&ni, &w) != 0) return AVA1_ERR_INTERNAL;
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

static void read_firmware(void) {
    SetSysFirmwareVersion v;
    snprintf(g_firmware, sizeof g_firmware, "unknown");
    if (R_FAILED(setsysInitialize())) return;
    if (R_SUCCEEDED(setsysGetFirmwareVersion(&v))) snprintf(g_firmware, sizeof g_firmware, "%s", v.display_version);
    setsysExit();
}

int node_start(char *why, size_t cap) {
    ava1_server_cfg_t cfg;
    ava1_data_cfg_t dc;
    int rc;
    mkdir("/config", 0755);
    mkdir(NS2_STATE_DIR, 0700);
    mkdir(NS2_STATE_DIR "/jobs", 0700);
    if ((rc = nx_posix_init(NS2_STATE_DIR)) != 0) {
        snprintf(why, cap, "The SD card cannot be written: %s", strerror(rc));
        return -1;
    }
    restore_recover();
    read_firmware();

    memset(&cfg, 0, sizeof cfg);
    cfg.port = NODE_PORT;
    if (ava1_identity_load_or_create(NS2_STATE_DIR "/identity", &cfg.identity) != 0) {
        snprintf(why, cap, "Cannot read or make this console's key (%s/identity)", NS2_STATE_DIR);
        return -1;
    }
    snprintf(cfg.name, sizeof cfg.name, "Switch 2");
    snprintf(cfg.peers_path, sizeof cfg.peers_path, NS2_STATE_DIR "/peers");
    cfg.ping_every_ms = 2000;
    cfg.dead_after_ms = 12000;
    cfg.handshake_ms = 10000;
    cfg.pairing_window_s = g_game ? 0 : PAIRING_S; /* the plugin has nowhere to show a code */
    cfg.on_pair_request = on_pair_request;
    cfg.log = on_log;
    cfg.on_end = on_end;
    cfg.rpc = rpc;

    memset(&dc, 0, sizeof dc);
    snprintf(dc.jobs_dir, sizeof dc.jobs_dir, NS2_STATE_DIR "/jobs");
    dc.may_write = policy_may_write;
    dc.may_read = may_read;
    dc.same_device = same_device;
    dc.workers_start = 2;
    dc.workers_min = 1;
    dc.workers_max = 4; /* the filesystem service answers few requests at once */
    /* A transfer that was cut off goes on without what is kept for it here, and as long as it is kept, the file
     * it was reading stays open: the console would not open that save again. */
    dc.park_ms = 1000;
    dc.fd_limit = 512; /* known, so that AVA1 need not open files until the console refuses */
    if (g_game) {      /* little memory, and a game may want the card */
        dc.workers_max = 2;
        dc.budget = 12u << 20;
        dc.ctl_cap = 8u << 20;
        dc.send_window = 8u << 20;
        dc.send_ahead = 4u << 20;
        dc.send_chunk = 1u << 20;
        dc.fd_limit = 224;
    }
    ava1_events_set_path(NS2_STATE_DIR "/events.txt");
    if ((rc = ava1_data_start(&dc)) != 0) {
        snprintf(why, cap, "Transfers cannot start: %s", strerror(-rc));
        return -1;
    }
    cfg.data = ava1_data_hooks();
    cfg.caps = AVA1_CAP_MGMT | AVA1_CAP_DATA_PLANE | AVA1_CAP_JOB_RECOVERY;
    if ((rc = ava1_server_start(&cfg)) != 0) {
        ava1_data_stop();
        snprintf(why, cap, "Cannot listen on port %d: %s", NODE_PORT, strerror(-rc));
        return -1;
    }
    g_started = 1;
    fprintf(stderr, "[node] NS2Upload helper " NODE_VERSION ", system %s, port %d\n", g_firmware, NODE_PORT);
    return 0;
}

static const char *volatile g_step = "";
const char *node_stop_step(void) { return g_step; }

static void *stop_main(void *arg) {
    int i;
    (void)arg;
    g_step = "no new connections";
    ava1_server_stop();
    g_step = "transfers";
    ava1_data_stop();
    g_step = "connections";
    while (ava1_server_conns() > 0 || ava1_server_rpc_inflight() > 0) svcSleepThread(50000000);
    g_step = "saves";
    saves_close_all();
    while (!saves_all_closed()) svcSleepThread(50000000);
    g_step = "threads";
    for (i = 0; i < 100 && nx_threads_running() > 0; i++) svcSleepThread(50000000);
    nx_threads_reap();
    g_step = NULL;
    return NULL;
}
int node_stop(void) {
    static pthread_t t;
    static int asked;
    if (!g_started) return 1;
    if (!asked) {
        asked = 1;
        if (ava1_thread_start(stop_main, NULL, &t) != 0) return 1;
    }
    if (g_step) return 0;
    pthread_join(t, NULL);
    g_started = 0;
    return 1;
}

/* ---- what goes over the network (the Makefile leads AVA1's calls here) ---- */
static _Atomic uint64_t g_carried;
ssize_t __real_send(int s, const void *b, size_t n, int flags);
ssize_t __wrap_send(int s, const void *b, size_t n, int flags) {
    ssize_t k = __real_send(s, b, n, flags);
    if (k > 0) g_carried += (uint64_t)k;
    return k;
}
ssize_t __real_recv(int s, void *b, size_t n, int flags);
ssize_t __wrap_recv(int s, void *b, size_t n, int flags) {
    ssize_t k = __real_recv(s, b, n, flags);
    if (k > 0) g_carried += (uint64_t)k;
    return k;
}

static void look_at(ava1_job_t *j, void *ctx) {
    node_traffic_t *t = ctx;
    if (!j->attached || j->finished || j->concluded_ms) return;
    if (j->kind == AVA1_JOB_UPLOAD) {
        t->receiving = 1;
        t->got += j->bytes_received;
        t->total += j->have_manifest ? j->m.bytes : 0;
    } else if (j->kind == AVA1_JOB_DOWNLOAD) t->sending = 1;
    else return;
    snprintf(t->root, sizeof t->root, "%.255s", j->kind == AVA1_JOB_DOWNLOAD && j->src[0] ? j->src : j->root);
}
void node_traffic(node_traffic_t *out) {
    static node_traffic_t last;
    static uint64_t carried, at, active;
    uint64_t now = ava1_mono_ms(), c = g_carried, rate = now > at ? (c - carried) * 1000 / (now - at) : 0;
    node_traffic_t t;
    memset(&t, 0, sizeof t);
    ava1_job_foreach(look_at, &t);
    t.rate = at && last.rate ? (last.rate * 3 + rate) / 4 : rate;
    carried = c;
    at = now;
    if (t.sending || t.receiving) active = now;
    else if (last.root[0] && now - active < 1500) { /* a backup is one short transfer after the other */
        uint64_t r = t.rate;
        t = last;
        t.rate = r;
    }
    *out = last = t;
}

int node_known(void) {
    static ava1_peers_t p;
    return ava1_peers_load(&p, NS2_STATE_DIR "/peers") == 0 ? p.n : -1;
}

void node_open_pairing(void) { ava1_server_open_pairing(PAIRING_S); }
void node_close_pairing(void) {
    ava1_server_open_pairing(0);
    pthread_mutex_lock(&g_mu);
    g_asking[0] = 0;
    pthread_mutex_unlock(&g_mu);
}

void node_state(node_state_t *out) {
    ava1_online_t on[4];
    unsigned opened = saves_opened(); /* first: a device that comes after the look below may open one at once */
    int n = ava1_server_online(on, 4);
    if (g_game) free_ended();
    memset(out, 0, sizeof *out);
    out->devices = n;
    if (n == 0) saves_close_until(opened);
    restore_devices(n > 0);
    if (n > 0) snprintf(out->device, sizeof out->device, "%s", on[0].name);
    out->pairing_open = ava1_server_pairing_open();
    pthread_mutex_lock(&g_mu);
    /* A request ends with the window, which a device that has paired closes; AVA1 gives an unconfirmed one 60 s. */
    if (g_asking[0] && (!out->pairing_open || armTicksToNs(armGetSystemTick() - g_asked_at) > 60000000000ull))
        g_asking[0] = 0;
    memcpy(out->asking, g_asking, sizeof out->asking);
    out->code = g_code;
    pthread_mutex_unlock(&g_mu);
}
