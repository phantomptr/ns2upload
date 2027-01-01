# The plugin, and the object that carries it into the program. Part of ../Makefile.
# What the program has and the plugin has not: the screen, and the plugin.
PLUGIN := $(BUILD)/plugin/main.o $(filter-out $(addprefix $(BUILD)/,main.o background.o screen.o view.o paint.o games.o),$(OWN)) \
	$(AVA1_OBJ) $(BUILD)/plugin_runtime.o $(BUILD)/plugin_server.o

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

