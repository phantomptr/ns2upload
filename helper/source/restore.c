#include "restore.h"

#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>

#include "ava1_data.h"
#include "ava1_ns2_gen.h"
#include "ava1_recv.h"
#include "ava1_thread.h"
#include "ava1_wire.h"
#include "policy.h"
#include "saves.h"
#include "swap.h"

#define WORK NS2_STATE_DIR "/restore"
#define DEVICE "ns2rs"
#define UNFINISHED "An earlier restore was interrupted and is not undone yet: close all games, then close NS2Upload on the console and open it again"
#define ASK_NS 120000000000ull

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static restore_view_t g_v;
static plan_t g_plan; /* while ASKING or WORKING */
static u64 g_asked_at, g_seen_at; /* asked; last time a device was connected */
static uint32_t g_done;

static int commit(void) {
    if (R_SUCCEEDED(fsdevCommitDevice(DEVICE))) return 0;
    fprintf(stderr, "[restore] the save's commit failed: 0x%x\n", fsdevGetLastResult());
    errno = EIO;
    return -1;
}

/* What swap.c needs for the plan's place; a save is mounted for writing. -2: there is no such save. */
static int begin(const plan_t *p, swap_t *s, char *why, size_t cap) {
    memset(s, 0, sizeof *s);
    s->work = WORK;
    s->prefix = "";
    s->done = &g_done;
    if (!p->save) return 0;
    s->prefix = DEVICE ":";
    s->commit = commit;
    return saves_mount_rw(p->save, DEVICE, &s->journal, why, cap);
}
static void end(const plan_t *p) {
    if (p->save) fsdevUnmountDevice(DEVICE);
}

void restore_recover(void) {
    uint64_t save = 0;
    char why[300] = "";
    plan_t p;
    swap_t s;
    mkdir(WORK, 0700);
    if (swap_unfinished(WORK, &save)) {
        int rc = -1;
        if (plan_load(&p, WORK, policy_may_restore, why, sizeof why) == 0) {
            if ((rc = begin(&p, &s, why, sizeof why)) == 0) {
                rc = swap_recover(&s, &p);
                end(&p);
            } else if (rc == -2) rc = swap_forget(WORK) == 0 ? 1 : -1; /* deleted since, and its files with it */
            plan_free(&p);
        }
        fprintf(stderr, "[restore] an interrupted restore was %s %s\n", rc == 0 ? "undone" : rc > 0 ? "left where things changed since" : "NOT undone:", why);
        g_v.state = AVA1_RESTORE_FAILED;
        snprintf(g_v.message, sizeof g_v.message, "%s",
                 rc == 0  ? "A restore was interrupted. Everything is as it was before it."
                 : rc < 0 ? "A restore was interrupted and could not be undone yet. Close all games, close NS2Upload and open it again."
                 : save   ? "A restore was interrupted, and the save has changed since. It stays as it is now; the one from before is in the backup."
                          : "A restore was interrupted. Everything is as it was before it, but for files that have changed since.");
        if (rc < 0) return; /* old/ is needed */
    }
    swap_clean(WORK);
}

static void finish(int state, const char *why) {
    pthread_mutex_lock(&g_mu);
    plan_free(&g_plan);
    g_v.state = state;
    snprintf(g_v.message, sizeof g_v.message, "%s", why);
    pthread_mutex_unlock(&g_mu);
    fprintf(stderr, "[restore] %s%s\n", state == AVA1_RESTORE_DONE ? "done" : "not done: ", why);
}

/* Small files that just arrived may be safe only in AVA1's log for some seconds, and it makes one again that is missing by then. So
 * before they are moved or deleted: all of them in their place. */
static int arrived(void) { return ava1_recv_settle(NS2_RESTORE_DIR, 1); }

static void *refuse(void *arg) {
    (void)arg;
    if (arrived() != 0) fprintf(stderr, "[restore] some of the refused files may come back; the next restore deletes them\n");
    swap_clean(WORK);
    finish(AVA1_RESTORE_FAILED, "It was refused on the console");
    return NULL;
}

static void *work(void *arg) {
    char why[300] = "";
    swap_t s;
    int rc, i;
    (void)arg;
    if (arrived() != 0) {
        swap_clean(WORK);
        finish(AVA1_RESTORE_FAILED, "The SD card is still busy with the files that just arrived. Nothing was changed: try again in a minute");
        return NULL;
    }
    appletBeginBlockingHomeButton(0); /* a game must not start on half of its save */
    saves_close_all();
    for (i = 0; i < 100 && !saves_all_closed(); i++) svcSleepThread(50000000);
    rc = begin(&g_plan, &s, why, sizeof why);
    if (rc == 0) {
        rc = swap_apply(&s, &g_plan, why, sizeof why);
        end(&g_plan);
    }
    if (rc == -2) snprintf(why + strlen(why), sizeof why - strlen(why), " (and it could not be undone: close NS2Upload and open it again)");
    else swap_clean(WORK);
    finish(rc == 0 ? AVA1_RESTORE_DONE : AVA1_RESTORE_FAILED, why);
    appletEndBlockingHomeButton();
    return NULL;
}

void restore_answer(int yes) {
    int go = 0, no = 0;
    pthread_mutex_lock(&g_mu);
    if (g_v.state == AVA1_RESTORE_ASKING) {
        g_done = 0;
        g_v.state = AVA1_RESTORE_WORKING;
        go = yes;
        no = !yes;
    }
    pthread_mutex_unlock(&g_mu);
    if (go && ava1_thread_start(work, NULL, NULL) != 0) finish(AVA1_RESTORE_FAILED, "The console could not start it");
    if (no && ava1_thread_start(refuse, NULL, NULL) != 0) {
        swap_clean(WORK);
        finish(AVA1_RESTORE_FAILED, "It was refused on the console");
    }
}

void restore_devices(int connected) {
    int late;
    pthread_mutex_lock(&g_mu);
    if (connected || g_v.state != AVA1_RESTORE_ASKING) g_seen_at = armGetSystemTick();
    late = armTicksToNs(armGetSystemTick() - g_seen_at) > 10000000000ull;
    pthread_mutex_unlock(&g_mu);
    if (late) restore_answer(0);
}

int restore_busy(void) {
    int b;
    pthread_mutex_lock(&g_mu);
    b = g_v.state == AVA1_RESTORE_WORKING;
    pthread_mutex_unlock(&g_mu);
    return b;
}

void restore_view(restore_view_t *out) {
    int late;
    pthread_mutex_lock(&g_mu);
    g_v.done = g_done;
    *out = g_v;
    late = g_v.state == AVA1_RESTORE_ASKING && armTicksToNs(armGetSystemTick() - g_asked_at) > ASK_NS;
    pthread_mutex_unlock(&g_mu);
    if (late) restore_answer(0);
}

static void text(char *out, size_t cap, const uint8_t *s, uint16_t n) {
    snprintf(out, cap, "%.*s", (int)n, (const char *)s);
    ava1_text_clean(out); /* it goes to the screen, and the console's escape codes start with ESC */
}

static int ask(const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_restore_ask_t a;
    char why[300] = "";
    uint64_t save;
    int rc = AVA1_ERR_PROTOCOL;
    if (ava1_restore_ask_decode(body, len, &a) != 0) return rc;
    pthread_mutex_lock(&g_mu);
    if (g_v.state == AVA1_RESTORE_ASKING || g_v.state == AVA1_RESTORE_WORKING) {
        snprintf(why, sizeof why, "The console is busy with another restore");
        rc = AVA1_ERR_BUSY;
    } else if (swap_unfinished(WORK, &save)) {
        snprintf(why, sizeof why, UNFINISHED);
        rc = AVA1_ERR_BUSY;
    } else if (plan_load(&g_plan, WORK, policy_may_restore, why, sizeof why) == 0) {
        memset(&g_v, 0, sizeof g_v);
        text(g_v.what, sizeof g_v.what, a.what, a.what_len);
        text(g_v.version, sizeof g_v.version, a.version, a.version_len);
        g_v.puts = g_plan.puts;
        g_v.dels = g_plan.dels;
        g_v.total = g_plan.n;
        g_v.save = g_plan.save != 0;
        g_v.state = AVA1_RESTORE_ASKING;
        g_done = 0;
        g_asked_at = armGetSystemTick();
        rc = AVA1_STATUS_OK;
    }
    pthread_mutex_unlock(&g_mu);
    if (rc != AVA1_STATUS_OK) ava1_rpc_msg(out, cap, out_len, "%s", why);
    else *out_len = 0;
    return rc;
}

int restore_rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    restore_view_t v;
    ava1_w_t w;
    ava1_w_init(&w, out, cap);
    if (method == AVA1_METHOD_RESTORE_ASK) return ask(body, len, out, cap, out_len);
    if (method == AVA1_METHOD_RESTORE_STATE) {
        ava1_restore_state_t s;
        restore_view(&v);
        memset(&s, 0, sizeof s);
        s.state = (uint8_t)v.state;
        s.done = v.done;
        s.total = v.total;
        s.message = (const uint8_t *)v.message;
        s.message_len = (uint16_t)strlen(v.message);
        if (ava1_restore_state_encode(&s, &w) != 0) return AVA1_ERR_INTERNAL;
    } else if (method == AVA1_METHOD_RESTORE_BEGIN) {
        static const char root[] = NS2_RESTORE_DIR;
        ava1_restore_begun_t b;
        uint64_t save;
        const char *busy = NULL;
        pthread_mutex_lock(&g_mu);
        if (g_v.state == AVA1_RESTORE_ASKING || g_v.state == AVA1_RESTORE_WORKING) busy = "The console is busy with another restore";
        else if (swap_unfinished(WORK, &save)) busy = UNFINISHED;
        if (!busy) {
            swap_clean(WORK);
            memset(&g_v, 0, sizeof g_v);
        }
        pthread_mutex_unlock(&g_mu);
        if (busy) {
            ava1_rpc_msg(out, cap, out_len, "%s", busy);
            return AVA1_ERR_BUSY;
        }
        memset(&b, 0, sizeof b);
        b.root = (const uint8_t *)root;
        b.root_len = sizeof root - 1;
        if (ava1_restore_begun_encode(&b, &w) != 0) return AVA1_ERR_INTERNAL;
    } else return -1;
    *out_len = w.len;
    return AVA1_STATUS_OK;
}
