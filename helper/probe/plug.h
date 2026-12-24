#define NAME "ns2probe"
#define DIR "/kaihen/plugins/" NAME
#define REPORT "sdmc:/config/ns2upload/plugin-probe.txt"
#include <switch.h>
typedef struct {
    u32 step, rc, crash, pad;
    u64 pc, lr;
} plug_state_t;
