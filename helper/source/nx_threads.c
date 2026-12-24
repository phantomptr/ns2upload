#include "nx_threads.h"

#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

int __real_pthread_join(pthread_t t, void **r);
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

/* Every thread, for nx_threads_each. */
#define MAX_THREADS 296
static struct {
    pthread_t id;
    void *start;
    int joining; /* somebody waits for its end */
} g_all[MAX_THREADS];
static void remember(pthread_t id, void *start) {
    int i;
    for (i = 0; i < MAX_THREADS; i++)
        if (!g_all[i].start) {
            g_all[i].id = id;
            g_all[i].start = start;
            g_all[i].joining = 0;
            return;
        }
}
int __wrap_pthread_join(pthread_t t, void **r) {
    int rc, i, known = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < MAX_THREADS; i++)
        if (g_all[i].start && pthread_equal(g_all[i].id, t)) known = 1, g_all[i].joining++;
    pthread_mutex_unlock(&g_mu);
    if (!known) {
        /* Joined already: its number may be another thread's by now, and waiting for that one never ends. */
        fprintf(stderr, "[threads] a thread was joined twice\n");
        return ESRCH;
    }
    rc = __real_pthread_join(t, r);
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < MAX_THREADS; i++)
        if (g_all[i].start && pthread_equal(g_all[i].id, t)) {
            g_all[i].start = NULL;
            break;
        }
    pthread_mutex_unlock(&g_mu);
    return rc;
}
void nx_threads_each(void (*fn)(void *, void *, int)) {
    int i;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < MAX_THREADS; i++)
        if (g_all[i].start) fn((void *)g_all[i].id, g_all[i].start, g_all[i].joining);
    pthread_mutex_unlock(&g_mu);
}

/* AVA1 1.0.23 can miss the wake-up that ends a download's reader (it looks whether to stop, and only then takes
 * the lock and waits), and then closing hangs: 3 times of 3 after a client was cut off again and again. Waking
 * without a reason is allowed, and every caller has to look again; so no wait is longer than a second. */
int __wrap_pthread_cond_wait(pthread_cond_t *c, pthread_mutex_t *m) {
    struct timespec t;
    int rc;
    clock_gettime(CLOCK_REALTIME, &t);
    t.tv_sec++;
    rc = pthread_cond_timedwait(c, m, &t);
    return rc == ETIMEDOUT ? 0 : rc;
}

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

/* The C library's fresh attribute is all zeros, and zero is its PTHREAD_CREATE_DETACHED: every thread started with
 * one looked detached, and was joined here as well as by whoever started it. POSIX says joinable. */
int __real_pthread_attr_init(pthread_attr_t *a);
int __wrap_pthread_attr_init(pthread_attr_t *a) {
    int rc = __real_pthread_attr_init(a);
    return rc ? rc : pthread_attr_setdetachstate(a, PTHREAD_CREATE_JOINABLE);
}

int __wrap_pthread_create(pthread_t *out, const pthread_attr_t *attr, void *(*fn)(void *), void *arg) {
    int state = PTHREAD_CREATE_JOINABLE, rc;
    pthread_attr_t joinable;
    thread_t_ *t;
    if (!attr || pthread_attr_getdetachstate(attr, &state) != 0 || state != PTHREAD_CREATE_DETACHED) {
        pthread_mutex_lock(&g_mu);
        if ((rc = __real_pthread_create(out, attr, fn, arg)) == 0) remember(*out, (void *)fn);
        pthread_mutex_unlock(&g_mu);
        return rc;
    }
    nx_threads_reap();
    if (!(t = malloc(sizeof *t))) return EAGAIN;
    t->fn = fn;
    t->arg = arg;
    joinable = *attr;
    (void)pthread_attr_setdetachstate(&joinable, PTHREAD_CREATE_JOINABLE);
    pthread_mutex_lock(&g_mu);
    if ((rc = __real_pthread_create(&t->id, &joinable, run, t)) == 0) {
        g_running++;
        remember(t->id, (void *)fn);
        *out = t->id;
    }
    pthread_mutex_unlock(&g_mu);
    if (rc != 0) free(t);
    return rc;
}
