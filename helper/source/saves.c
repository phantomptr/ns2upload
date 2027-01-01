#include "saves.h"

#include <limits.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>

#include "ava1_data.h"
#include "ava1_ns2_gen.h"
#include "ava1_wire.h"
#include "nx_posix.h"
#include "policy.h"

#define RC_IN_USE 0xE02 /* the filesystem's "target locked": the game has its save open */
#define NAME_MAX_BYTES 128
#define IDLE_S 15
#define LET_GO_MS 5000 /* a transfer that was cut off lets go of its files after about a second (node.c) */

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
/* The open saves, by nx_posix.c's folder number. With all places taken the oldest goes. */
static struct {
    u64 id;      /* 0: free, or closing */
    int closing; /* still mounted, because something in it is being read */
    u64 was;     /* the save that is closing */
    unsigned age;
    u64 used_at; /* opened, or last seen being read */
} g_open[NX_FOLDERS];
static unsigned g_age; /* saves opened so far */

static void device_name(int i, char out[16]) { snprintf(out, 16, "ns2sv%d", i); }

static void unmount_unused(void) {
    char dev[16];
    int i;
    for (i = 0; i < NX_FOLDERS; i++)
        if (g_open[i].closing && nx_posix_users(i) == 0) {
            device_name(i, dev);
            fsdevUnmountDevice(dev);
            g_open[i].closing = 0;
        }
}
static void close_one(int i) {
    if (!g_open[i].id) return;
    nx_posix_folder(i, NULL, NULL);
    g_open[i].was = g_open[i].id;
    g_open[i].id = 0;
    g_open[i].closing = 1;
    unmount_unused();
}

unsigned saves_opened(void) { return __atomic_load_n(&g_age, __ATOMIC_SEQ_CST); } /* no lock: a mount may hold it for long */
void saves_close_until(unsigned upto) {
    int i;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < NX_FOLDERS; i++)
        if (g_open[i].age <= upto) close_one(i);
    unmount_unused();
    pthread_mutex_unlock(&g_mu);
}
void saves_close_idle(void) {
    u64 now = armGetSystemTick();
    int i;
    if (pthread_mutex_trylock(&g_mu) != 0) return; /* one is being opened: the next time */
    for (i = 0; i < NX_FOLDERS; i++) {
        if (!g_open[i].id) continue;
        if (nx_posix_users(i) > 0) g_open[i].used_at = now;
        else if (armTicksToNs(now - g_open[i].used_at) > IDLE_S * 1000000000ull) {
            fprintf(stderr, "[saves] nobody reads save %016llx any more: closed\n", (unsigned long long)g_open[i].id);
            close_one(i);
        }
    }
    unmount_unused();
    pthread_mutex_unlock(&g_mu);
}
int saves_open_now(uint64_t *ids, int max) {
    int i, n = 0;
    if (pthread_mutex_trylock(&g_mu) != 0) return 0;
    for (i = 0; i < NX_FOLDERS && n < max; i++)
        if (g_open[i].id) ids[n++] = g_open[i].id;
    pthread_mutex_unlock(&g_mu);
    return n;
}
void saves_close_all(void) { saves_close_until(UINT_MAX); }
int saves_all_closed(void) {
    int i, n = 0;
    pthread_mutex_lock(&g_mu);
    unmount_unused();
    for (i = 0; i < NX_FOLDERS; i++) n += g_open[i].id != 0 || g_open[i].closing;
    pthread_mutex_unlock(&g_mu);
    return n == 0;
}

/* Every save of a user or of the console, one after the other; `each` returns 0 to stop. */
static Result walk(int (*each)(const FsSaveDataInfo *in, void *ctx), void *ctx) {
    FsSaveDataInfoReader r;
    FsSaveDataInfo in[8];
    s64 n = 0, i;
    int more = 1;
    Result rc = fsOpenSaveDataInfoReader(&r, FsSaveDataSpaceId_User);
    if (R_FAILED(rc)) return rc;
    while (more && R_SUCCEEDED(rc = fsSaveDataInfoReaderRead(&r, in, 8, &n)) && n > 0)
        for (i = 0; more && i < n; i++)
            if (in[i].save_data_type == FsSaveDataType_Account || in[i].save_data_type == FsSaveDataType_Device)
                more = each(&in[i], ctx);
    fsSaveDataInfoReaderClose(&r);
    return rc;
}

/* At most NAME_MAX_BYTES of a name, never half a letter. */
static uint16_t name_len(const char *s, size_t cap) {
    size_t n = strnlen(s, cap);
    if (n > NAME_MAX_BYTES)
        for (n = NAME_MAX_BYTES; n > 0 && ((unsigned char)s[n] & 0xC0) == 0x80; n--) {}
    return (uint16_t)n;
}

typedef struct {
    ava1_w_t w;
    uint32_t n;
    NsApplicationControlData *control; /* of the game `title_id`, when `named` */
    NacpLanguageEntry *lang;
    u64 title_id;
    int accounts, ns;
} listing_t;

static int list_one(const FsSaveDataInfo *in, void *ctx) {
    listing_t *l = ctx;
    ava1_save_info_t s;
    AccountProfile p;
    AccountProfileBase who;
    FsSaveDataExtraData x;
    memset(&s, 0, sizeof s);
    memset(&who, 0, sizeof who);
    s.save_id = in->save_data_id;
    s.title_id = in->application_id;
    s.kind = in->save_data_type;
    memcpy(s.user_id, &in->uid, 16);
    if (s.kind == AVA1_SAVE_USER && l->accounts && R_SUCCEEDED(accountGetProfile(&p, in->uid))) {
        if (R_FAILED(accountProfileGet(&p, NULL, &who))) who.nickname[0] = 0;
        accountProfileClose(&p);
    }
    s.user = (const uint8_t *)who.nickname;
    s.user_len = name_len(who.nickname, sizeof who.nickname);
    if (l->ns && l->title_id != s.title_id) {
        u64 got = 0;
        l->title_id = s.title_id;
        if (R_FAILED(nsGetApplicationControlData(NsApplicationControlSource_Storage, s.title_id, l->control, sizeof *l->control, &got)) ||
            got < sizeof l->control->nacp || R_FAILED(nacpGetLanguageEntry(&l->control->nacp, &l->lang)))
            l->lang = NULL;
    }
    s.title = (const uint8_t *)(l->lang ? l->lang->name : "");
    s.title_len = l->lang ? name_len(l->lang->name, sizeof l->lang->name) : 0;
    if (R_SUCCEEDED(fsReadSaveDataFileSystemExtraDataBySaveDataSpaceId(&x, sizeof x, FsSaveDataSpaceId_User, s.save_id))) {
        s.has_commit = s.has_saved_at = 1;
        s.commit = x.commit_id;
        s.saved_at = x.timestamp;
    }
    if (ava1_save_info_append(&l->w, &s) != 0) return 0;
    l->n++;
    return 1;
}

static int list(uint8_t *out, size_t cap, size_t *out_len) {
    listing_t l;
    ava1_save_list_t res;
    ava1_w_t w;
    uint8_t *blob = malloc(cap);
    Result rc;
    int st = AVA1_ERR_INTERNAL;
    memset(&l, 0, sizeof l);
    l.control = malloc(sizeof *l.control);
    if (blob && l.control) {
        ava1_w_init(&l.w, blob, cap);
        l.accounts = R_SUCCEEDED(accountInitialize(AccountServiceType_System));
        l.ns = R_SUCCEEDED(nsInitialize());
        rc = walk(list_one, &l);
        if (l.ns) nsExit();
        if (l.accounts) accountExit();
        if (R_FAILED(rc)) {
            ava1_rpc_msg(out, cap, out_len, "The console did not list its saves (0x%x)", rc);
            st = AVA1_ERR_IO;
        } else if (l.w.err == 0) {
            memset(&res, 0, sizeof res);
            res.saves = blob;
            res.saves_len = (uint32_t)l.w.len;
            res.saves_count = l.n;
            ava1_w_init(&w, out, cap);
            if (ava1_save_list_encode(&res, &w) == 0) {
                *out_len = w.len;
                st = AVA1_STATUS_OK;
            }
        }
    }
    free(l.control);
    free(blob);
    return st;
}

typedef struct {
    u64 id;
    FsSaveDataAttribute a;
    int found;
} wanted_t;
static int find_one(const FsSaveDataInfo *in, void *ctx) {
    wanted_t *f = ctx;
    if (in->save_data_id != f->id) return 1;
    f->a.application_id = in->application_id;
    f->a.uid = in->uid;
    f->a.save_data_type = in->save_data_type;
    f->a.save_data_rank = in->save_data_rank;
    f->a.save_data_index = in->save_data_index;
    f->found = 1;
    return 0;
}

/* Mounts the save as folder `i`; the virtual path goes to `root`. */
static Result mount(u64 id, int i, char root[64]) {
    FsFileSystem fs;
    char dev[16];
    wanted_t f;
    Result rc;
    memset(&f, 0, sizeof f);
    f.id = id;
    if (R_FAILED(rc = walk(find_one, &f))) return rc;
    if (!f.found) return MAKERESULT(Module_Libnx, LibnxError_NotFound);
    if (R_FAILED(rc = fsOpenReadOnlySaveDataFileSystem(&fs, FsSaveDataSpaceId_User, &f.a))) return rc;
    device_name(i, dev);
    if (fsdevMountDevice(dev, fs) < 0) return MAKERESULT(Module_Libnx, LibnxError_OutOfMemory); /* it closed fs */
    g_open[i].id = id;
    g_open[i].used_at = armGetSystemTick();
    nx_posix_folder(i, root, dev);
    return 0;
}

int saves_mount_rw(uint64_t id, const char *dev, uint64_t *journal, char *why, size_t cap) {
    FsSaveDataExtraData x;
    FsFileSystem fs;
    wanted_t f;
    Result rc;
    memset(&f, 0, sizeof f);
    f.id = id;
    rc = walk(find_one, &f);
    if (R_SUCCEEDED(rc) && !f.found) {
        snprintf(why, cap, "The console has no such save: start the game once, so that it makes one");
        return -2;
    }
    if (R_SUCCEEDED(rc)) rc = fsReadSaveDataFileSystemExtraDataBySaveDataSpaceId(&x, sizeof x, FsSaveDataSpaceId_User, id);
    if (R_SUCCEEDED(rc)) rc = fsOpenSaveDataFileSystem(&fs, FsSaveDataSpaceId_User, &f.a);
    if (R_SUCCEEDED(rc) && fsdevMountDevice(dev, fs) < 0) rc = MAKERESULT(Module_Libnx, LibnxError_OutOfMemory);
    if (R_FAILED(rc)) {
        if (rc == RC_IN_USE) snprintf(why, cap, "The save is in use: close the game first");
        else snprintf(why, cap, "The console did not open the save for writing (0x%x)", rc);
        return -1;
    }
    *journal = (uint64_t)x.journal_size;
    fprintf(stderr, "[restore] save %016llx: %lld bytes, journal %lld\n", (unsigned long long)id, (long long)x.data_size, (long long)x.journal_size);
    return 0;
}

/* Closes the save if it is open here: a mount shows it as it was then, and the console opens none twice. Waits for a
 * transfer that was cut off and still reads it. 0: it still does. g_mu is held, but not while waiting. */
static int let_go(u64 id) {
    int i, held, ms;
    for (ms = 0;; ms += 50) {
        for (i = 0; i < NX_FOLDERS; i++)
            if (id && g_open[i].id == id) close_one(i);
        unmount_unused();
        for (i = 0, held = 0; i < NX_FOLDERS; i++) held |= g_open[i].closing && g_open[i].was == id;
        if (!held || ms >= LET_GO_MS) return !held;
        pthread_mutex_unlock(&g_mu);
        svcSleepThread(50000000);
        pthread_mutex_lock(&g_mu);
    }
}

static int open_save(u64 id, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_save_opened_t o;
    ava1_w_t w;
    char root[64];
    int i, at = -1, old = 0;
    Result rc = 0;
    snprintf(root, sizeof root, NS2_SAVES_DIR "/%016llx", (unsigned long long)id);
    pthread_mutex_lock(&g_mu);
    if (!let_go(id)) {
        pthread_mutex_unlock(&g_mu);
        ava1_rpc_msg(out, cap, out_len, "The console is still reading this save for a backup that was cut off: try again");
        return AVA1_ERR_BUSY;
    }
    for (i = 0; i < NX_FOLDERS; i++) {
        if (!g_open[i].id && !g_open[i].closing) at = i;
        if (g_open[i].id && (!g_open[old].id || g_open[i].age < g_open[old].age)) old = i;
    }
    if (at < 0) {
        close_one(old);
        if (!g_open[old].closing) at = old;
    }
    if (at < 0) {
        pthread_mutex_unlock(&g_mu);
        ava1_rpc_msg(out, cap, out_len, "The console is still reading other saves: try again");
        return AVA1_ERR_BUSY;
    }
    if (R_SUCCEEDED(rc = mount(id, at, root))) g_open[at].age = __atomic_add_fetch(&g_age, 1, __ATOMIC_SEQ_CST);
    pthread_mutex_unlock(&g_mu);
    if (R_FAILED(rc)) {
        if (rc == RC_IN_USE) ava1_rpc_msg(out, cap, out_len, "The save is in use: close the game first");
        else ava1_rpc_msg(out, cap, out_len, "The console did not open the save (0x%x)", rc);
        return rc == RC_IN_USE ? AVA1_ERR_BUSY : AVA1_ERR_IO;
    }
    memset(&o, 0, sizeof o);
    o.root = (const uint8_t *)root;
    o.root_len = (uint16_t)strlen(root);
    ava1_w_init(&w, out, cap);
    if (ava1_save_opened_encode(&o, &w) != 0) return AVA1_ERR_INTERNAL;
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

int saves_rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_save_ref_t r;
    ava1_save_closed_t c;
    ava1_w_t w;
    int i;
    if (method == AVA1_METHOD_SAVE_LIST) return list(out, cap, out_len);
    if (method != AVA1_METHOD_SAVE_OPEN && method != AVA1_METHOD_SAVE_CLOSE) return -1;
    if (ava1_save_ref_decode(body, len, &r) != 0) return AVA1_ERR_PROTOCOL;
    if (method == AVA1_METHOD_SAVE_OPEN) return open_save(r.save_id, out, cap, out_len);
    memset(&c, 0, sizeof c);
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < NX_FOLDERS; i++)
        if (g_open[i].id == r.save_id) {
            c.too_deep = nx_posix_too_deep(i);
            close_one(i);
        }
    pthread_mutex_unlock(&g_mu);
    ava1_w_init(&w, out, cap);
    if (ava1_save_closed_encode(&c, &w) != 0) return AVA1_ERR_INTERNAL;
    *out_len = w.len;
    return AVA1_STATUS_OK;
}
