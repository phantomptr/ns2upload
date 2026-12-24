# The helper, ns2upload.nro. Runs inside the ounce-devkit image; from the PC use `make helper` in the root.
BUILD := build
NAME := ns2upload
VERSION := $(shell sed -n 's/^\#define NODE_VERSION "\(.*\)"/\1/p' source/node.h)
AVA1 := ../third_party/ava1/c

include $(DEVKITPRO)/libounce/switch2_rules

ARCH := $(SWITCH2_CPU) -mtp=soft -fPIE -ftls-model=local-exec
INC := -Isource -Isource/gen -I$(AVA1) -I$(AVA1)/gen -I$(AVA1)/third_party/monocypher -I$(AVA1)/third_party/blake3 -I$(LIBNX)/include
CFLAGS := -g -O2 -fno-omit-frame-pointer -std=gnu11 -ffunction-sections -fdata-sections $(ARCH) $(CPPFLAGS) -D_GNU_SOURCE $(INC)
# AVA1's own files: unmodified, with what newlib lacks declared up front.
AVA1_CFLAGS := $(CFLAGS) -include source/nx_compat.h -DBLAKE3_USE_NEON=0
LDFLAGS := -specs=$(LIBNX)/switch.specs $(ARCH) -Wl,--gc-sections \
	-Wl,--wrap=open -Wl,--wrap=close -Wl,--wrap=fsync -Wl,--wrap=rename \
	-Wl,--wrap=stat -Wl,--wrap=lstat -Wl,--wrap=opendir -Wl,--wrap=readdir -Wl,--wrap=closedir -Wl,--wrap=pthread_create -Wl,--wrap=pthread_join -Wl,--wrap=pthread_cond_wait -Wl,--wrap=pthread_attr_init

OWN := $(patsubst source/%.c,$(BUILD)/%.o,$(wildcard source/*.c source/gen/*.c))
AVA1_SRC := $(filter-out %/ava1_chacha_avx2.c,$(wildcard $(AVA1)/ava1_*.c)) $(AVA1)/gen/ava1_gen.c \
	$(AVA1)/third_party/monocypher/monocypher.c \
	$(addprefix $(AVA1)/third_party/blake3/,blake3.c blake3_dispatch.c blake3_portable.c)
AVA1_OBJ := $(patsubst $(AVA1)/%.c,$(BUILD)/ava1/%.o,$(AVA1_SRC))

.DEFAULT_GOAL := $(BUILD)/$(NAME).nro

$(BUILD)/$(NAME).nro: $(BUILD)/$(NAME).elf
	nacptool --create "NS2Upload" "phantomptr" "$(VERSION)" $(BUILD)/$(NAME).nacp
	elf2nro $< $@ --nacp=$(BUILD)/$(NAME).nacp --icon=$(LIBNX)/default_icon.jpg

$(BUILD)/$(NAME).elf: $(OWN) $(AVA1_OBJ)
	$(CC) $(LDFLAGS) $^ -o $@ -L$(LIBNX)/lib -lnx

$(BUILD)/%.o: source/%.c Makefile
	@mkdir -p $(@D)
	$(CC) $(CFLAGS) -Wall -Wextra -MMD -c $< -o $@

$(BUILD)/ava1/%.o: $(AVA1)/%.c source/nx_compat.h Makefile
	@mkdir -p $(@D)
	$(CC) $(AVA1_CFLAGS) -MMD -c $< -o $@

clean:
	rm -rf $(BUILD)
.PHONY: clean
-include $(OWN:.o=.d) $(AVA1_OBJ:.o=.d)
