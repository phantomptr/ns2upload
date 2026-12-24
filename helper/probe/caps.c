/* ns2caps: which of the console's services a homebrew program can use, for docs/DESIGN.md. Reads only, and
 * reports counts and result codes, never names or contents. Results on screen and on TCP 9141. */
#include <arpa/inet.h>
#include <dirent.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

static char g_out[8192];
static size_t g_len;
static void say(const char *fmt, ...) {
    char line[300];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    printf("%s\n", line);
    g_len += (size_t)snprintf(g_out + g_len, sizeof g_out - g_len, "%s\n", line);
    if (g_len >= sizeof g_out) g_len = sizeof g_out - 1;
    consoleUpdate(NULL);
}
static double ms(u64 t0) { return (double)armTicksToNs(armGetSystemTick() - t0) / 1e6; }

static void games(void) {
    static NsApplicationRecord rec[512];
    static NsApplicationControlData cd;
    NsApplicationOccupiedSize os;
    s32 n = 0, i, named = 0, icons = 0, sized = 0, native = 0;
    u64 got, t = armGetSystemTick();
    s64 sz = 0;
    Result rc = nsInitialize();
    if (R_FAILED(rc)) { say("games: ns 0x%x", rc); return; }
    rc = nsListApplicationRecord(rec, 512, 0, &n);
    say("games: list 0x%x, %d titles, %.0f ms", rc, n, ms(t));
    t = armGetSystemTick();
    for (i = 0; i < n; i++) {
        if ((rec[i].application_id >> 48) == 0x0400) native++;
        got = 0;
        rc = nsGetApplicationControlData(NsApplicationControlSource_Storage, rec[i].application_id, &cd, sizeof cd, &got);
        if (R_SUCCEEDED(rc)) { NacpLanguageEntry *e = NULL; if (R_SUCCEEDED(nacpGetLanguageEntry(&cd.nacp, &e)) && e && e->name[0]) named++; if (got > sizeof cd.nacp) icons++; }
        if (R_SUCCEEDED(nsCalculateApplicationOccupiedSize(rec[i].application_id, &os))) sized++;
    }
    say("  %d Switch 2 ids, %d with a name, %d with an icon, %d with sizes, last rc 0x%x, %.0f ms", native, named, icons, sized, rc, ms(t));
    rc = nsGetFreeSpaceSize(NcmStorageId_BuiltInUser, &sz);
    say("  internal storage free: 0x%x, %lld MiB", rc, (long long)sz >> 20);
    nsExit();
}

static void saves(void) {
    FsSaveDataInfoReader r;
    static FsSaveDataInfo in[64];
    FsSaveDataInfo first = {0};
    s64 n = 0;
    s32 users = 0;
    int total = 0, account = 0;
    Result rc = accountInitialize(AccountServiceType_System);
    if (R_SUCCEEDED(rc)) { rc = accountGetUserCount(&users); accountExit(); }
    say("users: 0x%x, %d", rc, users);
    rc = fsOpenSaveDataInfoReader(&r, FsSaveDataSpaceId_User);
    if (R_FAILED(rc)) { say("saves: list 0x%x", rc); return; }
    while (R_SUCCEEDED(rc = fsSaveDataInfoReaderRead(&r, in, 64, &n)) && n > 0)
        for (s64 i = 0; i < n; i++) {
            total++;
            if (in[i].save_data_type == FsSaveDataType_Account) { if (!account++) first = in[i]; }
        }
    fsSaveDataInfoReaderClose(&r);
    say("saves: list 0x%x, %d in all, %d belong to a user", rc, total, account);
    if (account) {
        FsFileSystem fs;
        FsDir d;
        s64 e = -1;
        FsSaveDataAttribute a = {.application_id = first.application_id, .uid = first.uid, .save_data_type = FsSaveDataType_Account};
        rc = fsOpenReadOnlySaveDataFileSystem(&fs, FsSaveDataSpaceId_User, &a);
        if (R_SUCCEEDED(rc)) {
            if (R_SUCCEEDED(fsFsOpenDirectory(&fs, "/", FsDirOpenMode_ReadDirs | FsDirOpenMode_ReadFiles, &d))) { fsDirGetEntryCount(&d, &e); fsDirClose(&d); }
            fsFsClose(&fs);
        }
        say("  open one read-only: 0x%x, %lld entries at its top", rc, (long long)e);
    }
}

static void album(void) {
    static CapsAlbumEntry e[2048];
    static const char *const where[] = {"internal", "SD card"};
    Result rc = capsaInitialize();
    if (R_FAILED(rc)) { say("album: 0x%x", rc); return; }
    for (int s = 0; s < 2; s++) {
        u64 n = 0, size = 0;
        int video = 0;
        rc = capsaGetAlbumFileList(s ? CapsAlbumStorage_Sd : CapsAlbumStorage_Nand, &n, e, 2048);
        for (u64 i = 0; R_SUCCEEDED(rc) && i < n; i++) if (e[i].file_id.content == CapsAlbumFileContents_Movie || e[i].file_id.content == CapsAlbumFileContents_ExtraMovie) video++;
        Result r2 = R_SUCCEEDED(rc) && n ? capsaGetAlbumFileSize(&e[0].file_id, &size) : 0;
        say("album, %s: 0x%x, %llu captures, %d videos; size of one 0x%x", where[s], rc, (unsigned long long)n, video, r2);
    }
    capsaExit();
}

static void hardware(void) {
    u32 pct = 0;
    PsmChargerType ch = 0;
    TsSession ts;
    float t = 0;
    s32 ti = 0;
    static u8 jpeg[2 << 20];
    u64 sz = 0;
    Result rc = psmInitialize();
    if (R_SUCCEEDED(rc)) { rc = psmGetBatteryChargePercentage(&pct); psmGetChargerType(&ch); psmExit(); }
    say("battery: 0x%x, %u%%, charger type %d", rc, pct, ch);
    rc = tsInitialize();
    if (R_SUCCEEDED(rc)) {
        rc = tsOpenSession(&ts, TsDeviceCode_LocationInternal);
        if (R_SUCCEEDED(rc)) { rc = tsSessionGetTemperature(&ts, &t); tsSessionClose(&ts); }
        say("temperature: session 0x%x, %.1f C; old call 0x%x, %d C", rc, t, tsGetTemperature(TsLocation_Internal, &ti), ti);
        tsExit();
    } else say("temperature: 0x%x", rc);
    rc = capsscInitialize();
    if (R_SUCCEEDED(rc)) {
        u64 t0 = armGetSystemTick();
        rc = capsscCaptureJpegScreenShot(&sz, jpeg, sizeof jpeg, ViLayerStack_Screenshot, 100000000);
        say("screen picture: 0x%x, %llu bytes, %.0f ms", rc, (unsigned long long)sz, ms(t0));
        capsscExit();
    } else say("screen picture: 0x%x", rc);
    rc = pmdmntInitialize();
    if (R_SUCCEEDED(rc)) { u64 pid = 0, prog = 0; rc = pmdmntGetApplicationProcessId(&pid); pmdmntExit();
        if (R_SUCCEEDED(rc) && R_SUCCEEDED(rc = pminfoInitialize())) { rc = pminfoGetProgramId(&prog, pid); pminfoExit(); }
        say("running game: 0x%x, id found %d", rc, prog != 0); } else say("running game: 0x%x", rc);
    rc = spsmInitialize(); say("power service opens: 0x%x", rc); if (R_SUCCEEDED(rc)) spsmExit();
    rc = nifmInitialize(NifmServiceType_User);
    if (R_SUCCEEDED(rc)) { NifmInternetConnectionType ty = 0; u32 bars = 0; NifmInternetConnectionStatus st = 0; rc = nifmGetInternetConnectionStatus(&ty, &bars, &st); nifmExit();
        say("network: 0x%x, type %d (1 Wi-Fi, 2 wired), %u bars", rc, ty, bars); } else say("network: 0x%x", rc);
}

static void folder(const char *p) {
    DIR *d = opendir(p);
    int n = 0;
    if (!d) { say("%s: none", p); return; }
    while (readdir(d)) n++;
    closedir(d);
    say("%s: %d entries", p, n);
}

int main(void) {
    PadState pad;
    int ls, one = 1;
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(9141)};
    consoleInit(NULL);
    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    padInitializeDefault(&pad);
    socketInitializeDefault();
    say("ns2caps 1");
    games(); saves(); album(); hardware();
    folder("/switch"); folder("/kaihen/plugins"); folder("/kaihen/contents"); folder("/kaihen/exefs_patches");
    say("CAPS DONE. PLUS closes.");
    ls = socket(AF_INET, SOCK_STREAM, 0);
    setsockopt(ls, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    if (bind(ls, (struct sockaddr *)&a, sizeof a) != 0 || listen(ls, 4) != 0) say("no listener");
    while (appletMainLoop()) {
        struct pollfd p = {.fd = ls, .events = POLLIN};
        padUpdate(&pad);
        if (padGetButtonsDown(&pad) & HidNpadButton_Plus) break;
        if (poll(&p, 1, 0) > 0) { int s = accept(ls, NULL, NULL); if (s >= 0) { send(s, g_out, g_len, 0); close(s); } }
        consoleUpdate(NULL);
    }
    close(ls);
    socketExit();
    consoleExit(NULL);
    return 0;
}
