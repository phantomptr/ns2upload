/* ns2probe: how the SD card and sockets behave for POSIX code. Works only in /switch/ns2upload/probe and
 * deletes it at the end. Prints the results, and sends them to whoever connects to TCP 9141. */
#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <unistd.h>

#define D "/switch/ns2upload/probe"
#define PORT 9141

static char g_out[16384];
static size_t g_len;

static void say(const char *fmt, ...) {
    char line[400];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    printf("%s\n", line);
    g_len += (size_t)snprintf(g_out + g_len, sizeof g_out - g_len, "%s\n", line);
    if (g_len >= sizeof g_out) g_len = sizeof g_out - 1;
    consoleUpdate(NULL);
}
/* rc is 0/-1 (or a descriptor): the outcome, errno and the raw filesystem result. */
static void res(const char *what, long rc) {
    int e = errno;
    if (rc >= 0) say("%-44s ok", what);
    else say("%-44s FAIL errno=%d (%s) rc=0x%x", what, e, strerror(e), fsdevGetLastResult());
}
static int put(const char *p, const char *text) {
    int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC, 0600), ok;
    if (fd < 0) return -1;
    ok = write(fd, text, strlen(text)) == (ssize_t)strlen(text);
    return close(fd) == 0 && ok ? 0 : -1;
}
static double secs(u64 t0) { return (double)armTicksToNs(armGetSystemTick() - t0) / 1e9; }

static void rename_tests(void) {
    struct stat st;
    int fd, fd2;
    char b[8] = {0};
    put(D "/a", "new"); put(D "/b", "old");
    res("rename onto an existing file", rename(D "/a", D "/b"));
    put(D "/a", "new"); put(D "/b", "old");
    fd = open(D "/b", O_RDWR);
    res("rename a file open for writing", rename(D "/b", D "/b2"));
    if (fd >= 0) {
        lseek(fd, 0, SEEK_SET);
        res("  read through the old descriptor", read(fd, b, 3));
        close(fd);
    }
    unlink(D "/b2"); put(D "/b", "old");
    fd = open(D "/b", O_RDONLY);
    res("rename a file open for reading", rename(D "/b", D "/b2"));
    close(fd);
    unlink(D "/b2"); put(D "/b", "old");
    fd = open(D "/b", O_RDONLY);
    res("unlink a file open for reading", unlink(D "/b"));
    close(fd);
    put(D "/b", "old");
    fd = open(D "/b", O_RDWR); errno = 0;
    fd2 = open(D "/b", O_RDONLY); res("open for reading while open for writing", fd2); if (fd2 >= 0) close(fd2);
    fd2 = open(D "/b", O_WRONLY); res("open for writing twice", fd2); if (fd2 >= 0) close(fd2);
    close(fd);
    fd = open(D "/b", O_RDONLY);
    fd2 = open(D "/b", O_WRONLY); res("open for writing while open for reading", fd2); if (fd2 >= 0) close(fd2);
    fd2 = open(D "/b", O_RDONLY); res("open for reading twice", fd2); if (fd2 >= 0) close(fd2);
    res("fsync on a read-only descriptor", fsync(fd));
    close(fd);
    mkdir(D "/d1", 0755); mkdir(D "/d2", 0755); put(D "/d1/x", "x");
    res("rename a folder onto an empty folder", rename(D "/d1", D "/d2"));
    unlink(D "/d1/x"); unlink(D "/d2/x"); rmdir(D "/d1"); rmdir(D "/d2");
    mkdir(D "/d1", 0755); put(D "/d1/x", "x");
    fd = open(D "/d1/x", O_RDONLY);
    res("rename a folder with an open file in it", rename(D "/d1", D "/d3"));
    close(fd);
    unlink(D "/d1/x"); unlink(D "/d3/x"); rmdir(D "/d1"); rmdir(D "/d3");
    fd = open(D, O_RDONLY); res("open() on a folder", fd); if (fd >= 0) close(fd);
    res("commit the sd card (fsdevCommitDevice)", R_SUCCEEDED(fsdevCommitDevice("sdmc")) ? 0 : -1);
    res("\"/switch\" resolves to the SD card", stat("/switch", &st));
    res("lstat", lstat(D "/b", &st));
    res("chmod", chmod(D "/b", 0600));
    put(D "/CaseTest", "x"); res("names ignore case", stat(D "/casetest", &st)); unlink(D "/CaseTest");
    fd = open(D "/a:b", O_WRONLY | O_CREAT, 0600); res("':' in a name", fd); if (fd >= 0) { close(fd); unlink(D "/a:b"); }
    fd = open(D "/dot.", O_WRONLY | O_CREAT, 0600); res("name ending in a dot", fd);
    if (fd >= 0) { close(fd); res("  same file without the dot", stat(D "/dot", &st)); unlink(D "/dot."); }
    fd = open(D "/\xe9\x87\x91\xe5\xba\xb8", O_WRONLY | O_CREAT, 0600); res("UTF-8 name", fd);
    if (fd >= 0) { close(fd); unlink(D "/\xe9\x87\x91\xe5\xba\xb8"); }
    fd = open(D "/hole", O_RDWR | O_CREAT, 0600);
    res("write past the end of a file", lseek(fd, 1 << 20, SEEK_SET) < 0 ? -1 : write(fd, "x", 1));
    close(fd); unlink(D "/hole");
}

static void size_tests(void) {
    struct statvfs v;
    int fd, n = 0, fds[1024], i;
    u64 t;
    bool ex = false;
    if (statvfs("/", &v) == 0) say("space: %llu MiB free of %llu MiB", (unsigned long long)v.f_bavail * v.f_frsize >> 20,
                                   (unsigned long long)v.f_blocks * v.f_frsize >> 20);
    fsIsExFatSupported(&ex);
    say("exFAT driver present: %d", ex);
    fd = open(D "/big", O_RDWR | O_CREAT, 0600);
    t = armGetSystemTick();
    res("grow a file to 5 GiB", ftruncate(fd, 5ll << 30));
    say("  took %.2f s", secs(t));
    close(fd); unlink(D "/big");
    for (; n < 1024; n++) if ((fds[n] = open(D "/b", O_RDONLY)) < 0) break;
    say("files open at once: %d, stopped by errno=%d rc=0x%x", n, errno, fsdevGetLastResult());
    for (i = 0; i < n; i++) close(fds[i]);
}

static void speed_tests(void) {
    static const size_t bs[] = {1u << 20, 4u << 20};
    const size_t total = 256u << 20;
    unsigned k;
    size_t i;
    int j, fd;
    u64 t;
    char p[64];
    char *buf = aligned_alloc(4096, 4u << 20);
    if (!buf) { say("no memory for the speed test"); return; }
    randomGet(buf, 4u << 20);
    for (k = 0; k < 2; k++) {
        fd = open(D "/speed", O_RDWR | O_CREAT | O_TRUNC, 0600);
        ftruncate(fd, (off_t)total);
        t = armGetSystemTick();
        for (i = 0; i < total; i += bs[k]) if (write(fd, buf, bs[k]) != (ssize_t)bs[k]) { res("speed write", -1); break; }
        fsync(fd);
        say("write %zu MiB blocks: %.0f MiB/s", bs[k] >> 20, 256 / secs(t));
        lseek(fd, 0, SEEK_SET);
        t = armGetSystemTick();
        for (i = 0; i < total; i += bs[k]) if (read(fd, buf, bs[k]) <= 0) break;
        say("read  %zu MiB blocks: %.0f MiB/s", bs[k] >> 20, 256 / secs(t));
        close(fd); unlink(D "/speed");
    }
    t = armGetSystemTick();
    for (j = 0; j < 200; j++) {
        snprintf(p, sizeof p, D "/s%d", j);
        fd = open(p, O_WRONLY | O_CREAT, 0600); write(fd, buf, 4096); fsync(fd); close(fd);
    }
    say("200 new 4 KiB files, each synced: %.2f s", secs(t));
    for (j = 0; j < 200; j++) { snprintf(p, sizeof p, D "/s%d", j); unlink(p); }
    free(buf);
}

static int g_ls = -1;
static void *block_in_poll(void *arg) {
    struct pollfd p = {.fd = g_ls, .events = POLLIN};
    (void)arg;
    poll(&p, 1, 1500);
    return NULL;
}
static int listen_on(int port) {
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_ANY)};
    int one = 1, s = socket(AF_INET, SOCK_STREAM, 0);
    if (s < 0) return -1;
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    return bind(s, (struct sockaddr *)&a, sizeof a) == 0 && listen(s, 4) == 0 ? s : -1;
}
static void socket_tests(void) {
    pthread_t th[20];
    int n, i, buf = 0;
    socklen_t sl = sizeof buf;
    u64 t;
    for (n = 4; n <= 20; n += 8) {
        for (i = 0; i < n; i++) pthread_create(&th[i], NULL, block_in_poll, NULL);
        svcSleepThread(200000000);
        t = armGetSystemTick();
        getsockopt(g_ls, SOL_SOCKET, SO_RCVBUF, &buf, &sl);
        say("%2d threads in poll: another socket call took %.2f s", n, secs(t));
        for (i = 0; i < n; i++) pthread_join(th[i], NULL);
    }
    buf = 4 << 20;
    res("SO_RCVBUF 4 MiB", setsockopt(g_ls, SOL_SOCKET, SO_RCVBUF, &buf, sizeof buf));
    getsockopt(g_ls, SOL_SOCKET, SO_RCVBUF, &buf, &sl);
    say("  SO_RCVBUF is now %d", buf);
}

int main(void) {
    SocketInitConfig c = *socketGetDefaultInitConfig();
    PadState pad;
    Result rc;
    u64 mem = 0;
    c.num_bsd_sessions = 14;
    c.tcp_rx_buf_max_size = 1u << 20;
    c.sb_efficiency = 8;
    consoleInit(NULL);
    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    padInitializeDefault(&pad);
    appletSetAutoSleepDisabled(true);
    rc = socketInitialize(&c);
    say("ns2probe 1");
    svcGetInfo(&mem, InfoType_TotalMemorySize, CUR_PROCESS_HANDLE, 0);
    say("applet type %d, memory %llu MiB, hos %u.%u.%u, sockets rc=0x%x", appletGetAppletType(),
        (unsigned long long)mem >> 20, HOSVER_MAJOR(hosversionGet()), HOSVER_MINOR(hosversionGet()),
        HOSVER_MICRO(hosversionGet()), rc);
    mkdir("/switch/ns2upload", 0755);
    res("make the test folder", mkdir(D, 0755));
    rename_tests();
    size_tests();
    speed_tests();
    unlink(D "/a"); unlink(D "/b"); unlink(D "/b2");
    res("remove the test folder", rmdir(D));
    g_ls = listen_on(PORT);
    if (g_ls >= 0) socket_tests();
    say("PROBE DONE. PLUS closes.");
    while (appletMainLoop()) {
        struct pollfd p = {.fd = g_ls, .events = POLLIN};
        padUpdate(&pad);
        if (padGetButtonsDown(&pad) & HidNpadButton_Plus) break;
        if (g_ls >= 0 && poll(&p, 1, 0) > 0) {
            int s = accept(g_ls, NULL, NULL);
            if (s >= 0) { send(s, g_out, g_len, 0); close(s); }
        }
        consoleUpdate(NULL);
    }
    if (g_ls >= 0) close(g_ls);
    socketExit();
    consoleExit(NULL);
    return 0;
}
