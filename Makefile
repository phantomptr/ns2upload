# NS2Upload. The console programs build inside an image that `make toolchain` makes once (docs/DEVELOPMENT.md).
DOCKER ?= docker --context default
IMAGE ?= ns2upload-toolchain
CONSOLE ?=
DEVKIT = $(DOCKER) run --rm --network none -u $(shell id -u):$(shell id -g) -v "$(CURDIR):/w"

AT ?=
.PHONY: where
where:
	$(DEVKIT) -w /w/helper $(IMAGE) sh -c '/opt/devkitpro/devkitA64/bin/aarch64-none-elf-addr2line -f -p -i -e build/ns2upload.elf $(AT)'

.PHONY: toolchain helper probe send send-probe test gen clean
toolchain:
	$(DOCKER) build -t $(IMAGE) - < helper/toolchain.Dockerfile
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
	cd engine && cargo test
# The helper's own calls, for both sides, after a change to schema/ns2.toml.
gen:
	cargo run -q --manifest-path third_party/ava1/Cargo.toml --target-dir engine/target/ava1-gen -p ava1-gen --locked -- \
		--ext ns2 --schema schema/ns2.toml --rust engine/crates/ns2-core/src/ns2_gen.rs --c-dir helper/source/gen \
		--source schema/ns2.toml --regenerate "run make gen"
clean:
	rm -rf helper/build helper/probe/build helper/tests/build

define nxlink
	@test -n "$(CONSOLE)" || { echo "CONSOLE=<the Switch 2's address> is needed"; exit 2; }
	$(DOCKER) run --rm --network host -v "$(CURDIR)/$(1):/nro:ro" --entrypoint /opt/devkitpro/tools/bin/nxlink $(IMAGE) -a $(CONSOLE) /nro/$(2)
endef
