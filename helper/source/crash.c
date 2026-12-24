/* Where a crash happened, in NS2_STATE_DIR/crash.txt: the console itself only says that there was a problem.
 * The addresses are offsets in ns2upload.elf: `make where AT="1234 5678"` names the lines. */
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <unistd.h>

#include "node.h"
#include "policy.h"

/* libnx runs the handler on this stack, once. */
alignas(16) u8 __nx_exception_stack[0x4000];
u64 __nx_exception_stack_size = sizeof __nx_exception_stack;
void __libnx_exception_handler(ThreadExceptionDump *c);

const char *crash_mark;

static char g_text[2048];
static size_t g_n;
#define SAY(...) (g_n += (size_t)snprintf(g_text + g_n, g_n < sizeof g_text ? sizeof g_text - g_n : 0, __VA_ARGS__))

static int mapped(u64 a) {
    MemoryInfo m;
    u32 page;
    return a && (a & 7) == 0 && R_SUCCEEDED(svcQueryMemory(&m, &page, a)) && (m.perm & Perm_R);
}

void __libnx_exception_handler(ThreadExceptionDump *c) {
    extern char __start__;
    u64 base = (u64)&__start__, fp = c->fp.x;
    int i, fd;
    SAY("NS2Upload helper " NODE_VERSION " crashed: error 0x%x, address 0x%llx\n", (unsigned)c->error_desc, (unsigned long long)c->far.x);
    SAY("at 0x%llx from 0x%llx", (unsigned long long)(c->pc.x - base), (unsigned long long)(c->lr.x - base));
    for (i = 0; i < 24 && mapped(fp); i++, fp = *(u64 *)fp) SAY(" 0x%llx", (unsigned long long)(((u64 *)fp)[1] - base));
    SAY("\n");
    for (i = 0; i < 29; i++) SAY("x%d=0x%llx%s", i, (unsigned long long)c->cpu_gprs[i].x, i % 6 == 5 ? "\n" : " ");
    SAY("sp=0x%llx\n\n", (unsigned long long)c->sp.x);
    if (g_n > sizeof g_text) g_n = sizeof g_text;
    if ((fd = open(NS2_STATE_DIR "/crash.txt", O_WRONLY | O_CREAT | O_APPEND, 0600)) >= 0) {
        (void)!write(fd, g_text, g_n);
        fsync(fd);
        close(fd);
    }
    if (!crash_mark) return;
    /* A plugin: the system would answer its crash with an error screen, and the console would have to restart. */
    if ((fd = open(crash_mark, O_WRONLY | O_CREAT, 0600)) >= 0) {
        fsync(fd);
        close(fd);
    }
    svcExitProcess();
}
