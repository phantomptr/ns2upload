#include <stdio.h>
#include <switch.h>

#include "nx_threads.h"

extern char __start__;

static void one(void *id, void *start, int joining) {
    Handle h = *(Handle *)id; /* libnx: a pthread_t points to its Thread, which begins with the handle */
    ThreadContext c;
    MemoryInfo m;
    u32 page;
    int i;
    Result rc = svcSetThreadActivity(h, ThreadActivity_Paused);
    if (joining) fprintf(stderr, "[where] %d wait for the next one, handle 0x%x\n", joining, h);
    if (R_FAILED(rc)) {
        fprintf(stderr, "[where] thread 0x%llx: 0x%x\n", (unsigned long long)((char *)start - &__start__), rc);
        return;
    }
    if (R_SUCCEEDED(svcGetThreadContext3(&c, h))) {
        u64 fp = c.fp;
        fprintf(stderr, "[where] thread 0x%llx: 0x%llx 0x%llx", (unsigned long long)((char *)start - &__start__),
                (unsigned long long)(c.pc.x - (u64)&__start__), (unsigned long long)(c.lr - (u64)&__start__));
        for (i = 0; i < 12 && fp && !(fp & 7) && R_SUCCEEDED(svcQueryMemory(&m, &page, fp)) && (m.perm & Perm_R); i++, fp = *(u64 *)fp)
            fprintf(stderr, " 0x%llx", (unsigned long long)(((u64 *)fp)[1] - (u64)&__start__));
        fprintf(stderr, "\n");
    }
    svcSetThreadActivity(h, ThreadActivity_Runnable);
}

void nx_threads_where(void) { nx_threads_each(one); }
