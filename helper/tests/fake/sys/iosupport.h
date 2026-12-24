/* The one thing nx_posix.c takes from the console's C library itself; test_nx_posix.c plays it. */
#pragma once
typedef struct {
    unsigned device, refcount;
    void *fileStruct;
} __handle;
__handle *__get_handle(int fd);
