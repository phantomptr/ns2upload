# Small test programs: ns2probe.nro (the SD card and sockets, main.c), ns2saves.nro (checks a backup of the
# saves, saves.c) and ns2caps.nro (which services
# answer, caps.c) and ns2plug.nro (what a plugin gets, plug.c and plugin.c). Runs inside the ounce-devkit image: `make probe` in the root.
BUILD := build
include $(DEVKITPRO)/libounce/switch2_rules
ARCH := $(SWITCH2_CPU) -mtp=soft -fPIE -ftls-model=local-exec
CFLAGS := -g -Wall -O2 -ffunction-sections $(ARCH) $(CPPFLAGS) -I$(LIBNX)/include
.DEFAULT_GOAL := all
all: $(BUILD)/ns2probe.nro $(BUILD)/ns2caps.nro $(BUILD)/ns2saves.nro $(BUILD)/ns2plug.nro
$(BUILD)/ns2probe.elf: main.c
$(BUILD)/ns2caps.elf: caps.c
$(BUILD)/ns2saves.elf: saves.c
$(BUILD)/%.elf:
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -specs=$(LIBNX)/switch.specs $< -o $@ -L$(LIBNX)/lib -lnx
$(BUILD)/%.nro: $(BUILD)/%.elf
	nacptool --create "$*" "phantomptr" "1" $(BUILD)/$*.nacp
	elf2nro $< $@ --nacp=$(BUILD)/$*.nacp --icon=$(LIBNX)/default_icon.jpg

# The plugin, with libkaihen's runtime (third_party/kaihen, ISC) and without libounce's large allocator.
KAIHEN := ../../third_party/kaihen/libkaihen
$(BUILD)/plugin_%.o: $(KAIHEN)/source/plugin_%.cpp
	@mkdir -p $(BUILD)
	$(CXX) -std=gnu++20 -O2 -Wno-missing-field-initializers -fno-exceptions -fno-rtti -ffunction-sections $(ARCH) $(CPPFLAGS) -I$(LIBNX)/include -c $< -o $@
$(BUILD)/plugin.elf: plugin.c plug.h $(BUILD)/plugin_runtime.o $(BUILD)/plugin_server.o
	$(CC) -I$(KAIHEN)/include $(CFLAGS) -specs=$(LIBNX)/switch.specs -Wl,--gc-sections $(filter-out %.h,$^) -o $@ -L$(LIBNX)/lib -lounce_core
$(BUILD)/plugin.nso: $(BUILD)/plugin.elf
	elf2nso $< $@
$(BUILD)/plugin_nso.s: $(BUILD)/plugin.nso
	cd $(BUILD) && bin2s -a 8 -H plugin_nso.h plugin.nso > plugin_nso.s
$(BUILD)/ns2plug.elf: plug.c plug.h $(BUILD)/plugin_nso.s
	$(CC) -I$(KAIHEN)/include $(CFLAGS) -I$(BUILD) -specs=$(LIBNX)/switch.specs plug.c $(BUILD)/plugin_nso.s -o $@ -L$(LIBNX)/lib -lnx
.PHONY: all
.PRECIOUS: $(BUILD)/%.elf
