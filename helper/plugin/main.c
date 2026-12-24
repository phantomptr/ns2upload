/* The helper as a kaiHEN plugin (source/background.h): the same node as the program's, with no screen and no button.
 * kaiHEN starts it with the console and it runs behind games, so it takes little and gives up early. */
#include <errno.h>
#include <fcntl.h>
#include <kaihen/plugin.h>
#include <malloc.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#include "background.h"
#include "node.h"
#include "nx_threads.h"
#include "saves.h"

u32 __nx_applet_type = AppletType_None;
size_t __nx_heap_size = 64u << 20;
u32 __nx_fs_num_sessions = 3;
void __appInit(void) {}
void __appExit(void) {}
void __libnx_init_time(void);

/* AVA1 uses it; only libounce's large allocator has it, which the plugin goes without. */
int posix_memalign(void **out, size_t align, size_t n) { return (*out = memalign(align, n)) ? 0 : ENOMEM; }

/* The C library starts its threads at the lowest priority a program may have, and a plugin's may not be that low:
 * take the lowest that it may. */
Result __real_threadCreate(Thread *t, ThreadFunc fn, void *arg, void *stack, size_t n, int prio, int core);
Result __wrap_threadCreate(Thread *t, ThreadFunc fn, void *arg, void *stack, size_t n, int prio, int core) {
    static int lowest = 0x3B;
    Result rc;
    int p = prio > lowest ? lowest : prio;
    while ((rc = __real_threadCreate(t, fn, arg, stack, n, p, core)) == KERNELRESULT(InvalidPriority) && p > 0x2C) p--;
    if (R_SUCCEEDED(rc) && p < lowest && prio > p) fprintf(stderr, "[background] threads run at 0x%x\n", lowest = p);
    if (R_FAILED(rc)) fprintf(stderr, "[background] no thread: 0x%x, %zu bytes of stack at %p, priority 0x%x\n", rc, n, stack, p);
    return rc;
}
/* It then lets each thread run on every core of the program, and gives up on the thread when that is refused. */
Result __real_svcSetThreadCoreMask(Handle thread, s32 core, u64 mask);
Result __wrap_svcSetThreadCoreMask(Handle thread, s32 core, u64 mask) {
    static int said;
    Result rc = __real_svcSetThreadCoreMask(thread, core, mask);
    if (R_FAILED(rc) && !said++) fprintf(stderr, "[background] threads stay on one core: 0x%x for 0x%llx\n", rc, (unsigned long long)mask);
    return 0;
}
Result __real_threadStart(Thread *t);
Result __wrap_threadStart(Thread *t) {
    Result rc = __real_threadStart(t);
    if (R_FAILED(rc)) fprintf(stderr, "[background] a thread does not start: 0x%x\n", rc);
    return rc;
}

#define TICK_NS 100000000ull
#define TICKS(s) ((s) * 1000000000ull / TICK_NS)

static Result no_commands(u32 id, const void *in, size_t n, void *out, size_t *out_n, void *ctx) {
    (void)id, (void)in, (void)n, (void)out, (void)ctx;
    *out_n = 0;
    return 0;
}
static uint64_t game(void) { return pluginRunningApplication(); }

static int touch(const char *path) {
    int fd = open(path, O_WRONLY | O_CREAT, 0600);
    if (fd < 0) return 0;
    fsync(fd);
    return close(fd) == 0;
}

static void forget_bad_starts(void) {
    unlink(BG_GUARD_2);
    unlink(BG_GUARD);
}

static int sockets_start(void) {
    SocketInitConfig c = *socketGetDefaultInitConfig();
    c.num_bsd_sessions = 12;
    c.tcp_rx_buf_size = 64u << 10;
    c.tcp_rx_buf_max_size = 256u << 10;
    c.tcp_tx_buf_size = 128u << 10;
    c.tcp_tx_buf_max_size = 512u << 10;
    c.sb_efficiency = 8;
    return R_SUCCEEDED(socketInitialize(&c));
}

/* What the C library has taken of the heap so far; it gives nothing back. Measured on a Switch 2: 7 MiB idle, up to
 * 31 in a backup, and more when one that was cut off is not gone yet. */
static void say_memory(void) {
    static size_t most;
    size_t now = (size_t)mallinfo().arena >> 20;
    if (now > most) fprintf(stderr, "[background] %zu of %zu MiB of memory needed\n", most = now, __nx_heap_size >> 20);
}

/* 1: devices can connect. When it starts together with the console, the network may not be ready yet: the caller tries again. */
static int come_up(int *sockets) {
    static char was[200];
    char trouble[200] = "the network service did not start";
    if ((*sockets || (*sockets = sockets_start())) && node_start(trouble, sizeof trouble) == 0) return 1;
    if (strcmp(was, trouble) != 0) fprintf(stderr, "[background] %s; trying again\n", trouble);
    snprintf(was, sizeof was, "%s", trouble);
    return 0;
}

static void serve(Handle leave) {
    int sockets = 0, up, proven = 0;
    unsigned tick;
    log_start();
    node_in_background(game);
    up = come_up(&sockets);
    for (tick = 1; R_FAILED(svcWaitSynchronizationSingle(leave, TICK_NS)); tick++) {
        node_state_t s;
        if (!up && tick % TICKS(5) == 0) up = come_up(&sockets);
        if (up) node_state(&s); /* closes what a device that went away has left open */
        saves_close_idle();
        if (tick % TICKS(2) == 0) nx_threads_reap();
        if (tick % TICKS(10) == 0) say_memory(), log_flush();
        if (tick == TICKS(BG_PROVEN_S)) forget_bad_starts();
        if (tick >= TICKS(BG_PROVEN_S) && up && !proven) {
            proven = 1;
            if (unlink(BG_TRIAL) == 0) unlink(BG_MANUAL); /* from now on it starts with the console */
            fprintf(stderr, "[background] runs well\n");
        }
    }
    for (tick = 0; !node_stop(); tick++) {
        svcSleepThread(50000000);
        if (tick < 400) continue; /* 20 s */
        fprintf(stderr, "[background] closing is stuck at: %s\n", node_stop_step());
        log_flush();
        svcExitProcess();
    }
    fprintf(stderr, "[background] closed\n");
    log_flush();
    if (sockets) socketExit();
}

int main(void) {
    static PluginService service;
    Handle ready = INVALID_HANDLE, control = INVALID_HANDLE, leave = INVALID_HANDLE;
    int run = 0;
    Result rc = pluginRuntimeInitializeWithService(&ready, &control);
    if (R_FAILED(rc)) return 0;
    rc = pluginServiceStart(&service, control, no_commands, NULL);
    if (R_SUCCEEDED(rc)) rc = pluginServiceAcceptExit(&service, &leave);
    if (R_SUCCEEDED(rc)) rc = fsInitialize();
    if (R_SUCCEEDED(rc)) rc = fsdevMountSdmc();
    if (R_SUCCEEDED(rc)) {
        struct stat st;
        /* The guard before anything that could go wrong. Without a place for it: do not run. */
        if (stat(BG_GUARD_2, &st) == 0) {
            touch(BG_MANUAL);
            touch(BG_GAVE_UP);
            unlink(BG_TRIAL);
            forget_bad_starts();
        } else {
            run = touch(stat(BG_GUARD, &st) == 0 ? BG_GUARD_2 : BG_GUARD);
        }
    }
    svcSignalEvent(ready);
    if (run) {
        if (R_SUCCEEDED(timeInitialize())) __libnx_init_time();
        serve(leave);
        timeExit();
        forget_bad_starts();
    }
    fsdevUnmountAll();
    fsExit();
    if (service.started) pluginServiceStop(&service);
    pluginRuntimeExit();
    return 0;
}
