#include "background.h"

#if !__has_include("plugin_nso.h")
/* Built without the plugin, as the console-testbed does: then there is none. */
void background_take_over(void) {}
void background_hand_over(void) {}
void background_switch(int on) { (void)on; }
bg_state_t background_state(void) { return BG_UNKNOWN; }
int background_gave_up(void) { return 0; }
#else
#include <kaihen.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#include "plugin_nso.h" /* the plugin's file, built into the program */

static Service g_hen;
static int g_have, g_running;
static bg_state_t g_state;

static int there(const char *path) {
    struct stat st;
    return stat(path, &st) == 0;
}
static int put(const char *path, const void *p, size_t n) {
    FILE *f = fopen(path, "wb");
    int ok = f && fwrite(p, 1, n, f) == n;
    if (f) ok = fclose(f) == 0 && ok;
    if (!ok) fprintf(stderr, "[background] cannot write %s\n", path);
    return ok;
}
static int current(void) {
    char *b = malloc(plugin_nso_size + 1);
    FILE *f = fopen(BG_NSO, "rb");
    int same = b && f && fread(b, 1, plugin_nso_size + 1, f) == plugin_nso_size && memcmp(b, plugin_nso, plugin_nso_size) == 0;
    if (f) fclose(f);
    free(b);
    return same;
}

/* 0, or how it failed. */
static Result act(HenPluginAction a) {
    HenPluginName name = {.name = BG_NAME};
    HenPluginActionStatus s = {0};
    Result rc = henRunPluginAction(&g_hen, &name, a);
    int i;
    for (i = 0; R_SUCCEEDED(rc) && i < 300; i++) {
        svcSleepThread(100000000);
        rc = henGetPluginActionStatus(&g_hen, &s);
        if (s.phase == HenPluginActionPhase_Finished) return s.result;
    }
    return R_FAILED(rc) ? rc : MAKERESULT(Module_Libnx, LibnxError_Timeout);
}
static int runs(void) {
    HenPluginName name = {.name = BG_NAME};
    HenPluginProcess p = {0};
    return R_SUCCEEDED(henGetPluginProcess(&g_hen, &name, &p)) && p.process_id != 0;
}

/* Everything kaiHEN needs, in an order in which it is never started with the console before it has been tried. */
static int install(void) {
    mkdir("/kaihen/plugins", 0755);
    mkdir(BG_DIR, 0755);
    mkdir(BG_DIR "/flags", 0755);
    if (!put(BG_MANUAL, "", 0) || !put(BG_TRIAL, "", 0)) return 0;
    unlink(BG_GUARD);
    unlink(BG_GUARD_2);
    unlink(BG_GAVE_UP);
    return put(BG_DIR "/new.tmp", plugin_nso, plugin_nso_size) && (unlink(BG_NSO), rename(BG_DIR "/new.tmp", BG_NSO) == 0);
}
static void take_away(void) {
    static const char *const files[] = {BG_NSO, BG_DIR "/" BG_NAME ".nsp", BG_DIR "/new.tmp", BG_MANUAL, BG_TRIAL, BG_GUARD, BG_GUARD_2, BG_GAVE_UP};
    size_t i;
    for (i = 0; i < sizeof files / sizeof *files; i++) unlink(files[i]);
    rmdir(BG_DIR "/flags");
    rmdir(BG_DIR); /* stays when somebody has put something else in it */
}

void background_take_over(void) {
    HenPluginActionStatus s;
    Service ro;
    Result rc = kaihenGetRoSession(&ro);
    if (R_SUCCEEDED(rc)) rc = kaihenOpenHomebrewSession(&ro, &g_hen);
    if (R_SUCCEEDED(rc)) {
        rc = henGetPluginActionStatus(&g_hen, &s); /* only a kaiHEN that can start and stop plugins knows it */
        if (R_FAILED(rc)) serviceClose(&g_hen);
    }
    if (R_FAILED(rc)) {
        fprintf(stderr, "[background] kaiHEN cannot start plugins: 0x%x\n", rc);
        return;
    }
    g_have = 1;
    g_running = runs();
    if (g_running) {
        rc = act(HenPluginAction_Stop);
        if (rc == KAIHEN_RESULT_PLUGIN_STILL_RUNNING) rc = act(HenPluginAction_Stop);
        if (R_FAILED(rc) && runs()) rc = act(HenPluginAction_ForceStop);
        fprintf(stderr, "[background] the plugin was stopped: 0x%x\n", rc);
    }
    g_state = there(BG_NSO) && (!there(BG_MANUAL) || there(BG_TRIAL)) ? BG_ON : BG_OFF;
    if (g_state == BG_ON && !g_running) fprintf(stderr, "[background] the plugin was not running\n");
    if (g_state == BG_ON && !current()) {
        fprintf(stderr, "[background] the plugin's file is brought up to date\n");
        if (!install()) g_state = BG_OFF;
    }
}
bg_state_t background_state(void) { return g_have ? g_state : BG_UNKNOWN; }
int background_gave_up(void) { return g_state == BG_OFF && there(BG_GAVE_UP); }

void background_switch(int on) {
    if (!g_have) return;
    if (on && install()) {
        g_state = BG_ON;
    } else {
        take_away();
        g_state = BG_OFF;
    }
    fprintf(stderr, "[background] switched %s\n", g_state == BG_ON ? "on" : "off");
}

void background_hand_over(void) {
    Result rc;
    if (!g_have) return;
    if (g_state == BG_ON) {
        rc = act(HenPluginAction_Start);
        fprintf(stderr, "[background] the plugin was started: 0x%x\n", rc);
    }
    serviceClose(&g_hen);
    g_have = 0;
}
#endif
