#include "card.h"

#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

#include "ava1_data.h"
#include "ava1_ns2_gen.h"
#include "ava1_wire.h"

int card_rpc(uint16_t method, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_card_list_t l;
    ava1_w_t blob, w;
    struct dirent *e;
    uint8_t *b;
    DIR *d;
    int rc = AVA1_STATUS_OK;
    if (method != AVA1_METHOD_CARD_LIST) return -1;
    if (!(d = opendir("/"))) {
        ava1_rpc_msg(out, cap, out_len, "The SD card cannot be read: %s", strerror(errno));
        return AVA1_ERR_IO;
    }
    memset(&l, 0, sizeof l);
    if (!(b = malloc(cap))) rc = AVA1_ERR_INTERNAL;
    ava1_w_init(&blob, b, b ? cap : 0);
    while (rc == AVA1_STATUS_OK && (e = readdir(d))) {
        ava1_card_entry_t c;
        struct stat st;
        char path[800];
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        /* A file that some program writes to cannot even be looked at; a folder can. Whoever wants to read it hears why
         * not: one such file must not hide all the others. */
        if (snprintf(path, sizeof path, "/%s", e->d_name) >= (int)sizeof path || stat(path, &st) != 0) memset(&st, 0, sizeof st);
        memset(&c, 0, sizeof c);
        c.name = (const uint8_t *)e->d_name;
        c.name_len = (uint16_t)strlen(e->d_name);
        c.folder = S_ISDIR(st.st_mode);
        if (ava1_card_entry_append(&blob, &c) != 0) rc = AVA1_ERR_INTERNAL;
        l.entries_count++;
    }
    closedir(d);
    if (rc == AVA1_STATUS_OK) {
        l.entries = b;
        l.entries_len = (uint32_t)blob.len;
        ava1_w_init(&w, out, cap);
        if (ava1_card_list_encode(&l, &w) != 0) rc = AVA1_ERR_INTERNAL;
        else *out_len = w.len;
    }
    free(b);
    return rc;
}
