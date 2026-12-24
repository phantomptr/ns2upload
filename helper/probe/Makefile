# Small test programs: ns2probe.nro (the SD card and sockets, main.c), ns2saves.nro (checks a backup of the
# saves, saves.c) and ns2caps.nro (which services
# answer, caps.c). Runs inside the ounce-devkit image: `make probe` in the root.
BUILD := build
include $(DEVKITPRO)/libounce/switch2_rules
ARCH := $(SWITCH2_CPU) -mtp=soft -fPIE -ftls-model=local-exec
CFLAGS := -g -Wall -O2 -ffunction-sections $(ARCH) $(CPPFLAGS) -I$(LIBNX)/include
.DEFAULT_GOAL := all
all: $(BUILD)/ns2probe.nro $(BUILD)/ns2caps.nro $(BUILD)/ns2saves.nro
$(BUILD)/ns2probe.elf: main.c
$(BUILD)/ns2caps.elf: caps.c
$(BUILD)/ns2saves.elf: saves.c
$(BUILD)/%.elf:
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -specs=$(LIBNX)/switch.specs $< -o $@ -L$(LIBNX)/lib -lnx
$(BUILD)/%.nro: $(BUILD)/%.elf
	nacptool --create "$*" "phantomptr" "1" $(BUILD)/$*.nacp
	elf2nro $< $@ --nacp=$(BUILD)/$*.nacp --icon=$(LIBNX)/default_icon.jpg
.PHONY: all
.PRECIOUS: $(BUILD)/%.elf
