/* ns2plug: puts the plugin of plugin.c on the card, never to be started by itself, starts it, shows what it found
 * and takes it away again. For docs/DESIGN.md, before the real plugin. */
#include <kaihen.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#include "plug.h"
#include "plugin_nso.h"

static int put(const char *path, const void *p, size_t n) {
    FILE *f = fopen(path, "wb");
    int ok = f && fwrite(p, 1, n, f) == n;
    if (f) ok = fclose(f) == 0 && ok;
    if (!ok) printf("cannot write %s\n", path);
    return ok;
}
static HenPluginActionStatus act(Service *hen, HenPluginAction a, const char *what) {
    HenPluginName name = {.name = NAME};
    HenPluginActionStatus s = {0};
    Result rc = henRunPluginAction(hen, &name, a);
    int i;
    for (i = 0; R_SUCCEEDED(rc) && i < 400; i++) {
        svcSleepThread(100000000);
        rc = henGetPluginActionStatus(hen, &s);
        if (s.phase == HenPluginActionPhase_Finished) break;
    }
    printf("%s: 0x%x, phase %u stage %u result 0x%x outcome %u, %d ms\n", what, rc, s.phase, s.stage, s.result, s.outcome, i * 100);
    consoleUpdate(NULL);
    return s;
}
static void ask(Service *hen) {
    HenPluginName name = {.name = NAME};
    HenPluginProcess p = {0};
    plug_state_t s = {0};
    Service me;
    Result alive = henGetPluginProcess(hen, &name, &p), rc = henOpenPlugin(hen, &name, &me);
    if (R_SUCCEEDED(rc)) {
        rc = serviceDispatchOut(&me, 0, s);
        serviceClose(&me);
    }
    printf("process 0x%x, ask 0x%x: step %u rc 0x%x, crash 0x%x at 0x%lx from 0x%lx\n", alive, rc, s.step, s.rc, s.crash, s.pc, s.lr);
}
static void show(void) {
    char line[200];
    FILE *f = fopen(REPORT, "r");
    while (f && fgets(line, sizeof line, f)) printf("%s", line);
    if (f) fclose(f);
}

int main(void) {
    PadState pad;
    Service ro, hen;
    HenStatus st = {0};
    HenPluginName n;
    int have = 0;
    u32 i;
    Result rc;
    consoleInit(NULL);
    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    padInitializeDefault(&pad);
    rc = kaihenGetRoSession(&ro);
    if (R_SUCCEEDED(rc)) rc = kaihenOpenHomebrewSession(&ro, &hen);
    have = R_SUCCEEDED(rc);
    if (have) rc = henGetStatus(&hen, &st);
    printf("HEN: 0x%x, protocol %u (built for %u)\n", rc, st.protocol_version, HEN_PROTOCOL_VERSION);
    for (i = 0; have && i < 16 && R_SUCCEEDED(henGetRunningPluginName(&hen, i, &n)); i++) printf("  running: %s\n", n.name);
    if (have) {
        HenPluginActionStatus s = {0};
        rc = henGetPluginActionStatus(&hen, &s);
        printf("plugin actions: 0x%x\n", rc);
        consoleUpdate(NULL);
        have = R_SUCCEEDED(rc);
    }
    if (have) {
        mkdir("/kaihen/plugins", 0755), mkdir(DIR, 0755), mkdir(DIR "/flags", 0755);
        unlink(REPORT + 5);
        /* The flag first: whatever happens next, the console does not start it by itself. */
        if (put(DIR "/flags/manual.flag", "", 0) && put(DIR "/" NAME ".nso", plugin_nso, plugin_nso_size)) {
            act(&hen, HenPluginAction_Start, "start");
            svcSleepThread(4000000000);
            show();
            ask(&hen);
            if (act(&hen, HenPluginAction_Stop, "stop").result) act(&hen, HenPluginAction_ForceStop, "force stop");
        }
        unlink(DIR "/" NAME ".nso"), unlink(DIR "/" NAME ".nsp"), unlink(DIR "/flags/manual.flag");
        rmdir(DIR "/flags");
        printf("taken away: %s\n", rmdir(DIR) == 0 ? "yes" : "NO");
    }
    printf("+ Close\n");
    while (appletMainLoop()) {
        padUpdate(&pad);
        if (padGetButtonsDown(&pad) & HidNpadButton_Plus) break;
        consoleUpdate(NULL);
    }
    if (have) serviceClose(&hen);
    consoleExit(NULL);
    return 0;
}
