#include "nx_threads.h"

#include <errno.h>
#include <pthread.h>
#include <stdlib.h>

int __real_pthread_create(pthread_t *out, const pthread_attr_t *attr, void *(*fn)(void *), void *arg);

typedef struct thread {
    pthread_t id;
    void *(*fn)(void *);
    void *arg;
    struct thread *next;
} thread_t_;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static thread_t_ *g_ended;
static int g_running;

static void *run(void *p) {
    thread_t_ *t = p;
    (void)t->fn(t->arg);
    pthread_mutex_lock(&g_mu); /* held while a thread is started, so t->id is known by now */
    t->next = g_ended;
    g_ended = t;
    g_running--;
    pthread_mutex_unlock(&g_mu);
    return NULL;
}

void nx_threads_reap(void) {
    thread_t_ *t, *next;
    pthread_mutex_lock(&g_mu);
    t = g_ended;
    g_ended = NULL;
    pthread_mutex_unlock(&g_mu);
    for (; t; t = next) {
        next = t->next;
        pthread_join(t->id, NULL);
        free(t);
    }
}

int nx_threads_running(void) {
    int n;
    pthread_mutex_lock(&g_mu);
    n = g_running;
    pthread_mutex_unlock(&g_mu);
    return n;
}

int __wrap_pthread_create(pthread_t *out, const pthread_attr_t *attr, void *(*fn)(void *), void *arg) {
    int state = PTHREAD_CREATE_JOINABLE, rc;
    pthread_attr_t joinable;
    thread_t_ *t;
    if (!attr || pthread_attr_getdetachstate(attr, &state) != 0 || state != PTHREAD_CREATE_DETACHED)
        return __real_pthread_create(out, attr, fn, arg);
    nx_threads_reap();
    if (!(t = malloc(sizeof *t))) return EAGAIN;
    t->fn = fn;
    t->arg = arg;
    joinable = *attr;
    (void)pthread_attr_setdetachstate(&joinable, PTHREAD_CREATE_JOINABLE);
    pthread_mutex_lock(&g_mu);
    if ((rc = __real_pthread_create(&t->id, &joinable, run, t)) == 0) {
        g_running++;
        *out = t->id;
    }
    pthread_mutex_unlock(&g_mu);
    if (rc != 0) free(t);
    return rc;
}
