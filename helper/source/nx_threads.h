/* Detached threads for the Switch. Its C library cannot detach: such a thread keeps its place among the 296 a
 * program gets, and its stack, after it has ended. AVA1 starts a few for every connection, so after some 70
 * connections there were none left, for the next homebrew either (measured 2026-12-23: hbmenu crashed).
 * pthread_create is linked with -Wl,--wrap: a detached thread is made joinable, and joined once it has ended. */
#ifndef NX_THREADS_H
#define NX_THREADS_H

/* Joins the ones that have ended. Also done each time one is started. */
void nx_threads_reap(void);
/* Detached threads that are still running. */
int nx_threads_running(void);

/* Where every thread stands, to stderr: for a program that is stuck. nx_where.c. */
void nx_threads_where(void);
/* fn(id, start function, how many wait for its end) for each thread that was started and not joined. */
void nx_threads_each(void (*fn)(void *id, void *start, int joining));

#endif
