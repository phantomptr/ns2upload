/* nx_threads.c: 2000 detached threads, some started by others, with room for 40 at a time. */
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <unistd.h>

#include "nx_threads.h"

int __real_pthread_create(pthread_t *out, const pthread_attr_t *attr, void *(*fn)(void *), void *arg);
int __real_pthread_join(pthread_t t, void **r);
static int g_places = 40, g_ran;
/* A place is taken until the thread is joined, as on the console. */
int limited_create(pthread_t *out, const pthread_attr_t *attr, void *(*fn)(void *), void *arg) {
    int rc, state;
    assert(pthread_attr_getdetachstate(attr, &state) == 0 && state == PTHREAD_CREATE_JOINABLE);
    if (__atomic_sub_fetch(&g_places, 1, __ATOMIC_SEQ_CST) < 0) {
        __atomic_add_fetch(&g_places, 1, __ATOMIC_SEQ_CST);
        return EAGAIN;
    }
    rc = __real_pthread_create(out, attr, fn, arg);
    assert(rc == 0);
    return rc;
}
int __wrap_pthread_join(pthread_t t, void **r) {
    int rc = __real_pthread_join(t, r);
    __atomic_add_fetch(&g_places, 1, __ATOMIC_SEQ_CST);
    return rc;
}

static void start(void *(*fn)(void *), void *arg) {
    pthread_attr_t a;
    pthread_t t;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    while (pthread_create(&t, &a, fn, arg) != 0) usleep(100);
    pthread_attr_destroy(&a);
}
static void *one(void *arg) {
    if (arg) start(one, NULL);
    __atomic_add_fetch(&g_ran, 1, __ATOMIC_SEQ_CST);
    return NULL;
}

int main(void) {
    int i;
    for (i = 0; i < 1000; i++) {
        while (nx_threads_running() >= 20) usleep(100); /* room for the one each of them starts */
        start(one, &g_ran);
    }
    while (nx_threads_running() > 0) usleep(100);
    nx_threads_reap();
    assert(g_ran == 2000 && g_places == 40);
    puts("threads ok");
    return 0;
}
