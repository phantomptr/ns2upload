/* The plugin of ns2plug.nro: what a kaiHEN plugin gets. Reads only, writes its report to REPORT, and ends when it
 * is asked to. Started by hand only (flags/manual.flag). */
#include <arpa/inet.h>
#include <kaihen/plugin.h>
#include <netinet/in.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/socket.h>
#include <unistd.h>

#include "plug.h"

u32 __nx_applet_type = AppletType_None;
size_t __nx_heap_size = 0x400000;
u32 __nx_fs_num_sessions = 2;
void __appInit(void) {}
void __appExit(void) {}

static char g_out[6000];
static size_t g_len;
__attribute__((format(printf, 1, 2))) static void say(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    g_len += (size_t)vsnprintf(g_out + g_len, sizeof g_out - g_len, fmt, ap);
    va_end(ap);
    if (g_len >= sizeof g_out) g_len = sizeof g_out - 1;
}
static void report(void) {
    FILE *f = fopen(REPORT, "w");
    if (!f) return;
    fwrite(g_out, 1, g_len, f);
    fclose(f);
    fsdevCommitDevice("sdmc");
}

/* Not svcGetResourceLimit*: the plugin's program may not call it, and the kernel ends it without a word. */
static void memory(void) {
    u64 v = 0;
    void *at;
    u32 mb;
    svcGetInfo(&v, InfoType_TotalMemorySize, CUR_PROCESS_HANDLE, 0);
    say("memory: %llu MiB for this process", (unsigned long long)v >> 20);
    svcGetInfo(&v, InfoType_UsedMemorySize, CUR_PROCESS_HANDLE, 0);
    say(", %llu KiB used\n", (unsigned long long)v >> 10);
    report();
    /* Shared with the rest of the system: not more than we could want, and for a moment. */
    for (mb = 8; mb <= 32; mb *= 2) {
        Result rc, back;
        say("  heap of %u MiB:", mb);
        report();
        rc = svcSetHeapSize(&at, (u64)mb << 20);
        back = svcSetHeapSize(&at, __nx_heap_size);
        say(" 0x%x, back 0x%x\n", rc, back);
        if (R_FAILED(rc) || R_FAILED(back)) break;
    }
}
static void network(void) {
    SocketInitConfig c = *socketGetDefaultInitConfig();
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(9142)};
    Result rc;
    int s;
    c.tcp_tx_buf_size = c.tcp_rx_buf_size = 0x8000;
    c.tcp_tx_buf_max_size = c.tcp_rx_buf_max_size = 0;
    c.sb_efficiency = 2;
    rc = socketInitialize(&c);
    say("network: 0x%x", rc);
    if (R_FAILED(rc)) {
        say("\n");
        return;
    }
    s = socket(AF_INET, SOCK_STREAM, 0);
    say(", socket %s, listen %s, address %s\n", s >= 0 ? "ok" : "no", s >= 0 && bind(s, (void *)&a, sizeof a) == 0 && listen(s, 1) == 0 ? "ok" : "no",
        gethostid() ? "known" : "none");
    if (s >= 0) close(s);
    socketExit();
}
static void saves(void) {
    FsSaveDataInfoReader r;
    static FsSaveDataInfo in[8];
    s64 n = 0, i;
    int all = 0, opened = 0;
    Result rc = fsOpenSaveDataInfoReader(&r, FsSaveDataSpaceId_User), last = 0;
    say("saves: list 0x%x", rc);
    if (R_FAILED(rc)) {
        say("\n");
        return;
    }
    while (R_SUCCEEDED(rc = fsSaveDataInfoReaderRead(&r, in, 8, &n)) && n > 0)
        for (i = 0; i < n; i++) {
            FsFileSystem fs;
            FsSaveDataExtraData x;
            FsSaveDataAttribute a = {.application_id = in[i].application_id, .uid = in[i].uid, .save_data_type = in[i].save_data_type,
                                     .save_data_rank = in[i].save_data_rank, .save_data_index = in[i].save_data_index};
            if (in[i].save_data_type != FsSaveDataType_Account && in[i].save_data_type != FsSaveDataType_Device) continue;
            all++;
            last = fsReadSaveDataFileSystemExtraDataBySaveDataSpaceId(&x, sizeof x, FsSaveDataSpaceId_User, in[i].save_data_id);
            if (R_SUCCEEDED(last)) last = fsOpenReadOnlySaveDataFileSystem(&fs, FsSaveDataSpaceId_User, &a);
            if (R_FAILED(last)) continue;
            opened++;
            fsFsClose(&fs);
        }
    fsSaveDataInfoReaderClose(&r);
    say(", %d of %d opened, last 0x%x\n", opened, all, last);
}
static void services(void) {
    SetSysFirmwareVersion v;
    u8 b[16];
    s32 users = 0;
    Result rc = setsysInitialize();
    if (R_SUCCEEDED(rc)) rc = setsysGetFirmwareVersion(&v), setsysExit();
    say("firmware 0x%x", rc);
    rc = csrngInitialize();
    if (R_SUCCEEDED(rc)) rc = csrngGetRandomBytes(b, sizeof b), csrngExit();
    say(", random 0x%x", rc);
    rc = accountInitialize(AccountServiceType_System);
    if (R_SUCCEEDED(rc)) rc = accountGetUserCount(&users), accountExit();
    say(", users 0x%x", rc);
    rc = nsInitialize();
    if (R_SUCCEEDED(rc)) nsExit();
    say(", games 0x%x", rc);
    rc = timeInitialize();
    if (R_SUCCEEDED(rc)) timeExit();
    say(", clock 0x%x\n", rc);
}

/* How far it got, for ns2plug to ask: also where nothing can be written yet. */
static plug_state_t g_state;
static Result tell(u32 id, const void *in, size_t n, void *out, size_t *out_n, void *ctx) {
    (void)id, (void)in, (void)n, (void)ctx;
    memcpy(out, &g_state, sizeof g_state);
    *out_n = sizeof g_state;
    return 0;
}
static Result step(u32 at, Result rc) {
    g_state.step = at;
    g_state.rc = rc;
    return rc;
}
alignas(16) u8 __nx_exception_stack[0x4000];
u64 __nx_exception_stack_size = sizeof __nx_exception_stack;
void __libnx_exception_handler(ThreadExceptionDump *c) {
    extern char __start__;
    u64 base = (u64)&__start__;
    g_state.crash = c->error_desc;
    g_state.pc = c->pc.x - base;
    g_state.lr = c->lr.x - base;
    for (;;) svcSleepThread(1000000000); /* stays, to be asked; ns2plug ends it by force */
}

int main(void) {
    Handle ready = INVALID_HANDLE, control = INVALID_HANDLE, leave = INVALID_HANDLE;
    static PluginService service;
    Result rc = pluginRuntimeInitializeWithService(&ready, &control);
    if (R_FAILED(rc)) return rc;
    rc = pluginServiceStart(&service, control, tell, NULL);
    if (R_SUCCEEDED(rc)) rc = pluginServiceAcceptExit(&service, &leave);
    if (R_SUCCEEDED(rc)) rc = svcSignalEvent(ready);
    if (R_SUCCEEDED(rc) && R_FAILED(step(1, fsInitialize()))) svcWaitSynchronizationSingle(leave, UINT64_MAX);
    else if (R_SUCCEEDED(rc)) {
        step(2, rc = fsdevMountSdmc());
        say("plugin: runs, card 0x%x\n", rc);
        report(), step(3, 0);
        memory(), report(), step(4, 0);
        services(), report(), step(5, 0);
        saves(), report(), step(6, 0);
        network(), step(7, 0);
        say("end\n");
        report();
        svcWaitSynchronizationSingle(leave, UINT64_MAX);
        fsdevUnmountAll();
        fsExit();
    }
    if (service.started) pluginServiceStop(&service);
    pluginRuntimeExit();
    return 0;
}
