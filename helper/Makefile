# The helper, ns2upload.nro, with its plugin (plugin/main.c) inside. Runs inside the ounce-devkit image; from the PC use `make helper` in the root.
BUILD := build
NAME := ns2upload
VERSION := $(shell sed -n 's/^\#define NODE_VERSION "\(.*\)"/\1/p' source/node.h)
AVA1 := ../third_party/ava1/c
# Only libkaihen of it (ISC). Before the image's own copy, which is older.
KAIHEN := ../third_party/kaihen/libkaihen

include $(DEVKITPRO)/libounce/switch2_rules

ARCH := $(SWITCH2_CPU) -mtp=soft -fPIE -ftls-model=local-exec
INC := -I$(KAIHEN)/include -Isource -Isource/gen -I$(AVA1) -I$(AVA1)/gen -I$(AVA1)/third_party/monocypher -I$(AVA1)/third_party/blake3 -I$(LIBNX)/include
CFLAGS := -g -O2 -fno-omit-frame-pointer -std=gnu11 -ffunction-sections -fdata-sections $(ARCH) $(INC) $(CPPFLAGS) -D_GNU_SOURCE
# AVA1's own files: unmodified, with what newlib lacks declared up front.
AVA1_CFLAGS := $(CFLAGS) -include source/nx_compat.h -DBLAKE3_USE_NEON=0
LDFLAGS := -specs=$(LIBNX)/switch.specs $(ARCH) -Wl,--gc-sections \
	-Wl,--wrap=open -Wl,--wrap=close -Wl,--wrap=fsync -Wl,--wrap=rename \
	-Wl,--wrap=stat -Wl,--wrap=lstat -Wl,--wrap=opendir -Wl,--wrap=readdir -Wl,--wrap=closedir -Wl,--wrap=pthread_create -Wl,--wrap=pthread_join -Wl,--wrap=pthread_attr_init

OWN := $(patsubst source/%.c,$(BUILD)/%.o,$(wildcard source/*.c source/gen/*.c))
AVA1_SRC := $(filter-out %/ava1_chacha_avx2.c,$(wildcard $(AVA1)/ava1_*.c)) $(AVA1)/gen/ava1_gen.c \
	$(AVA1)/third_party/monocypher/monocypher.c \
	$(addprefix $(AVA1)/third_party/blake3/,blake3.c blake3_dispatch.c blake3_portable.c)
AVA1_OBJ := $(patsubst $(AVA1)/%.c,$(BUILD)/ava1/%.o,$(AVA1_SRC))

# What the program has and the plugin has not: the screen, and the plugin.
PLUGIN := $(BUILD)/plugin/main.o $(filter-out $(BUILD)/main.o $(BUILD)/background.o,$(OWN)) \
	$(BUILD)/plugin/ava1_send.o $(filter-out %/ava1_send.o,$(AVA1_OBJ)) $(BUILD)/plugin_runtime.o $(BUILD)/plugin_server.o

.DEFAULT_GOAL := $(BUILD)/$(NAME).nro

$(BUILD)/$(NAME).nro: $(BUILD)/$(NAME).elf
	nacptool --create "NS2Upload" "phantomptr" "$(VERSION)" $(BUILD)/$(NAME).nacp
	elf2nro $< $@ --nacp=$(BUILD)/$(NAME).nacp --icon=$(LIBNX)/default_icon.jpg

$(BUILD)/plugin/ava1_send.c: $(AVA1)/ava1_send.c plugin/small_send.sh
	@mkdir -p $(@D)
	sh plugin/small_send.sh $< > $@
$(BUILD)/plugin/ava1_send.o: $(BUILD)/plugin/ava1_send.c source/nx_compat.h
	$(CC) $(AVA1_CFLAGS) -MMD -c $< -o $@

# Without libounce's large allocator, whose fixed costs do not fit.
$(BUILD)/plugin.elf: LDFLAGS += -Wl,--wrap=threadCreate -Wl,--wrap=threadStart -Wl,--wrap=svcSetThreadCoreMask
$(BUILD)/plugin.elf: $(PLUGIN)
	$(CC) $(LDFLAGS) $^ -o $@ -L$(LIBNX)/lib -lounce_core
$(BUILD)/plugin.nso: $(BUILD)/plugin.elf
	elf2nso $< $@
$(BUILD)/plugin_nso.h $(BUILD)/plugin_nso.s &: $(BUILD)/plugin.nso
	cd $(BUILD) && bin2s -a 8 -H plugin_nso.h plugin.nso > plugin_nso.s
$(BUILD)/plugin_nso.o: $(BUILD)/plugin_nso.s
	$(CC) $(ARCH) -c $< -o $@
$(BUILD)/background.o: $(BUILD)/plugin_nso.h
$(BUILD)/background.o: CFLAGS += -I$(BUILD)
$(BUILD)/plugin_%.o: $(KAIHEN)/source/plugin_%.cpp Makefile
	@mkdir -p $(@D)
	$(CXX) -std=gnu++20 -g -O2 -Wno-missing-field-initializers -fno-exceptions -fno-rtti -ffunction-sections -fdata-sections $(ARCH) $(CPPFLAGS) -I$(LIBNX)/include -c $< -o $@
$(BUILD)/plugin/%.o: plugin/%.c Makefile
	@mkdir -p $(@D)
	$(CC) $(CFLAGS) -Wall -Wextra -MMD -c $< -o $@

$(BUILD)/$(NAME).elf: $(OWN) $(AVA1_OBJ) $(BUILD)/plugin_nso.o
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
-include $(BUILD)/plugin/main.d $(OWN:.o=.d) $(AVA1_OBJ:.o=.d)
