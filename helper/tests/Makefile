# The helper's console-independent parts, on the PC.
CC ?= cc
CFLAGS := -g -O1 -std=gnu11 -Wall -Wextra -Wno-unused-parameter -fsanitize=address,undefined -I../source -Ifake
.PHONY: test
test: build/test_policy build/test_nx_posix
	timeout 20 build/test_policy
	timeout 20 build/test_nx_posix
build/test_policy: test_policy.c ../source/policy.c ../source/policy.h
	@mkdir -p build
	$(CC) $(CFLAGS) $(filter %.c,$^) -o $@
build/test_nx_posix: test_nx_posix.c ../source/nx_posix.c ../source/policy.c ../source/nx_posix.h ../source/policy.h fake/switch.h
	@mkdir -p build
	$(CC) $(CFLAGS) -D_GNU_SOURCE -Dpread=nx_pread -Dpwrite=nx_pwrite \
		-D__card_stat=card_stat -Wl,--wrap=unlink,--wrap=stat,--wrap=lstat,--wrap=opendir,--wrap=readdir $(filter %.c,$^) -o $@
