#include <assert.h>
#include <stdio.h>

#include "policy.h"

int main(void) {
    static const char *const open_to_all[] = {"/switch", "/switch/app.nro", "/ns2test", "/config/other", "/Nintendo2",
                                              "/kaihen-backup", "/a~1", "/switch/ns2upload", "/x..y/...z", "/kaihen.old/x", "/switch/a./b "};
    static const char *const kept[] = {"/", "/config/", "/config/ns2upload", "/Config/NS2Upload/peers",
                                       "/config/NS2UPL~1/identity", "", "switch", "sdmc:/switch", "/switch/../config/ns2upload",
                                       "/switch/./a", "/switch//a", "/a:b",
                                       "/config./ns2upload/identity", "/config/ns2upload. /identity", "/config\\ns2upload\\identity"};
    static const char *const read_only[] = {"/Nintendo", "/nintendo/Contents", "/kaihen", "/KAIHEN/bin/hen/main", "/config", "/CONFIG", "/kaihen./x", "/Nintendo /x", "/\\Nintendo\\x",
                                            NS2_SAVES_DIR "/0123456789abcdef"};
    size_t i;
#define EACH(list) for (i = 0; i < sizeof list / sizeof *list; i++)
    EACH(open_to_all) assert(policy_may_read(open_to_all[i]) && policy_may_write(open_to_all[i]));
    EACH(kept) assert(!policy_may_read(kept[i]) && !policy_may_write(kept[i]));
    EACH(read_only) assert(policy_may_read(read_only[i]) && !policy_may_write(read_only[i]));
    assert(policy_may_read(NS2_LOG_FILE) && !policy_may_write(NS2_LOG_FILE));
    assert(policy_may_restore("/kaihen/plugins/a.nso") && policy_may_restore("/switch/a") && !policy_may_restore("/Nintendo/a"));
    EACH(kept) assert(!policy_may_restore(kept[i]));
    assert(policy_may_write(NS2_RESTORE_DIR) && !policy_may_read(NS2_RESTORE_DIR) && !policy_may_write(NS2_STATE_DIR "/restore") &&
           !policy_may_write(NS2_RESTORE_DIR "/../../identity") && !policy_may_restore(NS2_RESTORE_DIR));
    assert(policy_is_state_dir("/Config/ns2upload") && !policy_is_state_dir("/config/ns2upload/jobs") && !policy_is_state_dir("/config"));
    assert(policy_is_save(NS2_SAVES_DIR "/1/a") && policy_is_save(NS2_SAVES_DIR) && !policy_is_save(NS2_SAVES_DIR "2/a"));
    puts("policy ok");
    return 0;
}
