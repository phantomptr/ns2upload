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
    assert(!attr || (pthread_attr_getdetachstate(attr, &state) == 0 && state == PTHREAD_CREATE_JOINABLE));
    if (__atomic_sub_fetch(&g_places, 1, __ATOMIC_SEQ_CST) < 0) {
        __atomic_add_fetch(&g_places, 1, __ATOMIC_SEQ_CST);
        return EAGAIN;
    }
    rc = __real_pthread_create(out, attr, fn, arg);
    assert(rc == 0);
    return rc;
}
int counted_join(pthread_t t, void **r) {
    int rc = __real_pthread_join(t, r);
    __atomic_add_fetch(&g_places, 1, __ATOMIC_SEQ_CST);
    return rc;
}

/* The console's: a fresh attribute says detached. */
int __real_pthread_attr_init(pthread_attr_t *a);
int zero_attr_init(pthread_attr_t *a) {
    int rc = __real_pthread_attr_init(a);
    return rc ? rc : pthread_attr_setdetachstate(a, PTHREAD_CREATE_DETACHED);
}
static void *seven(void *arg) { (void)arg; return (void *)7; }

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
    for (i = 0; i < 200; i++) { /* a thread that is not detached is its starter's to join, once */
        pthread_attr_t a;
        pthread_t t;
        void *r = NULL;
        assert(pthread_attr_init(&a) == 0 && pthread_create(&t, i % 2 ? &a : NULL, seven, NULL) == 0);
        if (i % 3 == 0) nx_threads_reap();
        assert(nx_threads_running() == 0 && pthread_join(t, &r) == 0 && r == (void *)7);
        if (i == 0) assert(pthread_join(t, NULL) == ESRCH);
        pthread_attr_destroy(&a);
    }
    assert(g_places == 40);
    { /* a wait nobody ends */
        pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
        pthread_cond_t c = PTHREAD_COND_INITIALIZER;
        pthread_mutex_lock(&m);
        assert(pthread_cond_wait(&c, &m) == 0 && pthread_mutex_unlock(&m) == 0);
    }
    puts("threads ok");
    return 0;
}
