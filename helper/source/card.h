/* The call card.list (schema/ns2.toml). An AVA1 status and the reply body, or -1: not this call. */
#ifndef CARD_H
#define CARD_H

#include <stddef.h>
#include <stdint.h>

int card_rpc(uint16_t method, uint8_t *out, size_t cap, size_t *out_len);

#endif
