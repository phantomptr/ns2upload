# NS2Upload. The console programs build inside the ounce-devkit image (docs/DEVELOPMENT.md).
DOCKER ?= docker --context default
IMAGE ?= ounce-devkit
CONSOLE ?=
DEVKIT = $(DOCKER) run --rm --network none -u $(shell id -u):$(shell id -g) -v "$(CURDIR):/w"

.PHONY: helper probe send send-probe test clean
helper:
	$(DEVKIT) -w /w/helper $(IMAGE) make -j8
probe:
	$(DEVKIT) -w /w/helper/probe $(IMAGE) make
# hbmenu must show "Waiting for nxlink to connect" (press Y there). The program lands in /switch.
send: helper
	$(call nxlink,helper/build,ns2upload.nro)
send-probe: probe
	$(call nxlink,helper/probe/build,$(or $(PROBE),ns2probe).nro)
test:
	$(MAKE) -C helper/tests
	python3 -m unittest discover -s tests
clean:
	rm -rf helper/build helper/probe/build helper/tests/build

define nxlink
	@test -n "$(CONSOLE)" || { echo "CONSOLE=<the Switch 2's address> is needed"; exit 2; }
	$(DOCKER) run --rm --network host -v "$(CURDIR)/$(1):/nro:ro" --entrypoint /opt/devkitpro/tools/bin/nxlink $(IMAGE) -a $(CONSOLE) /nro/$(2)
endef
