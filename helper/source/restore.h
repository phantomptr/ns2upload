/* Putting files back (schema/ns2.toml, restore.*): the plan is uploaded, the person in front of the console
 * agrees with a button, and swap.c exchanges the files. */
#ifndef RESTORE_H
#define RESTORE_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    int state; /* AVA1_RESTORE_* */
    char what[128], version[64], message[300];
    uint32_t puts, dels, done, total;
    int save;
} restore_view_t;

/* Before anything else uses the card: undoes a restore the power interrupted. */
void restore_recover(void);
int restore_rpc(uint16_t method, const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len);
void restore_view(restore_view_t *out);
/* The button. Ignored unless it is asking. */
void restore_answer(int yes);
/* Called all the time. A question nobody has waited for in 10 s goes away. */
void restore_devices(int connected);
int restore_busy(void);

#endif
