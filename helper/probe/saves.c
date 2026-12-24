/* ns2saves: the SHA-256 of every file in every save, read with the console's own calls and none of the
 * helper's code, to check a backup against (tools/check_saves.py). Reads only. Results on TCP 9141. */
#include <arpa/inet.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>
#include <sys/socket.h>
#include <unistd.h>

static char *g_out;
static size_t g_len, g_cap = 1 << 20;
static int g_files, g_bad;
static void out(const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(g_out + g_len, g_cap - g_len, fmt, ap);
    va_end(ap);
    if (n > 0 && (size_t)n < g_cap - g_len) g_len += (size_t)n;
}

static Result hash_file(FsFileSystem *fs, const char *path, u8 sum[32]) {
    static u8 buf[1 << 20];
    Sha256Context c;
    FsFile f;
    s64 at = 0;
    u64 n = 1;
    Result rc = fsFsOpenFile(fs, path, FsOpenMode_Read, &f);
    if (R_FAILED(rc)) return rc;
    sha256ContextCreate(&c);
    while (n && R_SUCCEEDED(rc = fsFileRead(&f, at, buf, sizeof buf, FsReadOption_None, &n))) {
        sha256ContextUpdate(&c, buf, n);
        at += (s64)n;
    }
    sha256ContextGetHash(&c, sum);
    fsFileClose(&f);
    return rc;
}

static void folder(FsFileSystem *fs, const char *path, const char *save) {
    FsDirectoryEntry *e = malloc(sizeof *e);
    char *sub = malloc(FS_MAX_PATH + 1);
    FsDir d;
    s64 n;
    Result rc = fsFsOpenDirectory(fs, path, FsDirOpenMode_ReadDirs | FsDirOpenMode_ReadFiles, &d);
    if (R_SUCCEEDED(rc)) {
        while (R_SUCCEEDED(rc = fsDirRead(&d, &n, 1, e)) && n == 1) {
            u8 sum[32];
            int i;
            if (snprintf(sub, FS_MAX_PATH, "%s/%s", path[1] ? path : "", e->name) >= FS_MAX_PATH) { g_bad++; continue; }
            if (e->type == FsDirEntryType_Dir) { folder(fs, sub, save); continue; }
            if (R_FAILED(hash_file(fs, sub, sum))) { g_bad++; continue; }
            out("%s ", save);
            for (i = 0; i < 32; i++) out("%02x", sum[i]);
            out(" %s\n", sub + 1);
            g_files++;
        }
        fsDirClose(&d);
    }
    if (R_FAILED(rc)) g_bad++;
    free(sub);
    free(e);
}

int main(void) {
    PadState pad;
    int ls, one = 1, saves = 0;
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(9141)};
    FsSaveDataInfoReader r;
    FsSaveDataInfo in;
    s64 n = 0;
    consoleInit(NULL);
    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    padInitializeDefault(&pad);
    socketInitializeDefault();
    g_out = malloc(g_cap);
    printf("ns2saves: reading...\n");
    consoleUpdate(NULL);
    if (R_SUCCEEDED(fsOpenSaveDataInfoReader(&r, FsSaveDataSpaceId_User))) {
        while (R_SUCCEEDED(fsSaveDataInfoReaderRead(&r, &in, 1, &n)) && n == 1) {
            FsSaveDataAttribute at = {.application_id = in.application_id, .uid = in.uid, .save_data_type = in.save_data_type,
                                      .save_data_rank = in.save_data_rank, .save_data_index = in.save_data_index};
            FsFileSystem fs;
            char id[64];
            const u8 *u = (const u8 *)&in.uid;
            int i, k;
            if (in.save_data_type != FsSaveDataType_Account && in.save_data_type != FsSaveDataType_Device) continue;
            k = snprintf(id, sizeof id, "save:%d:", in.save_data_type);
            for (i = 0; i < 16; i++) k += snprintf(id + k, sizeof id - k, "%02x", u[i]);
            snprintf(id + k, sizeof id - k, ":%016lX", in.application_id);
            saves++;
            if (R_FAILED(fsOpenReadOnlySaveDataFileSystem(&fs, FsSaveDataSpaceId_User, &at))) { g_bad++; continue; }
            folder(&fs, "/", id);
            fsFsClose(&fs);
        }
        fsSaveDataInfoReaderClose(&r);
    }
    out("end %d saves, %d files, %d unreadable\n", saves, g_files, g_bad);
    printf("%d saves, %d files, %d unreadable\nSAVES DONE. PLUS closes.\n", saves, g_files, g_bad);
    ls = socket(AF_INET, SOCK_STREAM, 0);
    setsockopt(ls, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    if (bind(ls, (struct sockaddr *)&a, sizeof a) != 0 || listen(ls, 4) != 0) printf("no listener\n");
    while (appletMainLoop()) {
        struct pollfd p = {.fd = ls, .events = POLLIN};
        padUpdate(&pad);
        if (padGetButtonsDown(&pad) & HidNpadButton_Plus) break;
        if (poll(&p, 1, 0) > 0) {
            int s = accept(ls, NULL, NULL);
            size_t at = 0;
            ssize_t k = 1;
            while (s >= 0 && at < g_len && (k = send(s, g_out + at, g_len - at, 0)) > 0) at += (size_t)k;
            if (s >= 0) close(s);
        }
        consoleUpdate(NULL);
    }
    close(ls);
    socketExit();
    consoleExit(NULL);
    return 0;
}
