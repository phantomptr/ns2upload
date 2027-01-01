# The helper's console-independent parts, on the PC.
CC ?= cc
CFLAGS := -g -O1 -std=gnu11 -Wall -Wextra -Wno-unused-parameter -fsanitize=address,undefined -I../source -Ifake
.PHONY: test
test: build/test_policy build/test_nx_posix build/test_swap build/test_threads build/test_view
	timeout 20 build/test_policy
	timeout 20 build/test_nx_posix
	timeout 60 build/test_swap
	timeout 60 build/test_threads
	timeout 60 build/test_view build
build/test_policy: test_policy.c ../source/policy.c ../source/policy.h
	@mkdir -p build
	$(CC) $(CFLAGS) $(filter %.c,$^) -o $@
build/test_nx_posix: test_nx_posix.c ../source/nx_posix.c ../source/policy.c ../source/nx_posix.h ../source/policy.h fake/switch.h fake/sys/iosupport.h
	@mkdir -p build
	$(CC) $(CFLAGS) -D_GNU_SOURCE -Dpread=nx_pread -Dpwrite=nx_pwrite \
		-D__card_stat=card_stat -Wl,--wrap=unlink,--wrap=stat,--wrap=lstat,--wrap=opendir,--wrap=readdir,--wrap=closedir,--wrap=lseek $(filter %.c,$^) -o $@ -lpthread
build/test_swap: test_swap.c ../source/swap.c ../source/swap.h
	@mkdir -p build
	$(CC) $(CFLAGS) -D_GNU_SOURCE -Wl,--wrap=unlink,--wrap=rename,--wrap=mkdir,--wrap=rmdir,--wrap=open,--wrap=write \
		$(filter %.c,$^) -o $@
# Draws every page of the TV: build/*.ppm
build/test_view: test_view.c ../source/view.c ../source/paint.c $(wildcard ../source/*.h)
	@mkdir -p build
	$(CC) $(CFLAGS) -O2 -I../source/gen -I../../third_party/ava1/c -I../../third_party/ava1/c/gen $(filter %.c,$^) -o $@ -lm
build/test_threads: test_threads.c ../source/nx_threads.c ../source/nx_threads.h
	@mkdir -p build
	sed 's/__real_pthread_create/limited_create/g; s/__real_pthread_join/counted_join/g; s/__real_pthread_attr_init/zero_attr_init/g' ../source/nx_threads.c > build/nx_threads_limited.c
	$(CC) $(CFLAGS) -Wl,--wrap=pthread_create,--wrap=pthread_join,--wrap=pthread_attr_init test_threads.c build/nx_threads_limited.c -o $@ -lpthread
