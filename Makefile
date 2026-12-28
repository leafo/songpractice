# Builds for the RG DS Plus (BananaOS), an arm64 handheld without X11 or Wayland.
# HANDHELD is the device's SSH address, such as root@192.168.4.81.
.PHONY: handheld-sysroot handheld handheld-app handheld-deploy handheld-songs

TARGET = aarch64-unknown-linux-gnu
CROSS = aarch64-linux-gnu
OUT = target/handheld
SYSROOT = $(OUT)/lib
RUBBERBAND = rubberband-4.0.0
RUBBERBAND_SHA256 = af050313ee63bc18b35b2e064e5dce05b276aaf6d1aa2b8a82ced1fe2f8028e9
BINARY = target/$(TARGET)/release/songpractice

NEED_HANDHELD = @test -n "$(HANDHELD)" || { echo "Set HANDHELD=root@<ip>"; exit 1; }
APP = $(OUT)/app/songpractice
ZIP = $(OUT)/songpractice-bananaos.zip
VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
DEVICE_TMP = /data/songpractice-deploy
DEVICE_SONGS = /data/home/songpractice/songs
STORE = RNDS_STORE_PLATFORM=banana RNDS_STORE_DATA=$(DEVICE_TMP) /usr/share/banana/apps/store/rocknixds-store
# The charts to copy to the device.
SONGS ?= sample_songs/*.json

# The device's own libraries, because this computer's glibc can be newer. Only the
# startup objects come from the cross compiler's package.
handheld-sysroot:
	$(NEED_HANDHELD)
	mkdir -p $(SYSROOT)
	scp -Oq $(HANDHELD):/lib/libc.so.6 $(HANDHELD):/lib/libm.so.6 $(HANDHELD):/lib/libmvec.so.1 \
		$(HANDHELD):/lib/ld-linux-aarch64.so.1 $(HANDHELD):/lib/libgcc_s.so.1 \
		$(HANDHELD):/usr/lib/libSDL2-2.0.so.0 $(SYSROOT)/
	cp $(addprefix /usr/$(CROSS)/lib/,Scrt1.o crt1.o crti.o crtn.o libc_nonshared.a) $(SYSROOT)/
	ln -sf libSDL2-2.0.so.0 $(SYSROOT)/libSDL2.so
	echo 'GROUP ( libm.so.6 AS_NEEDED ( libmvec.so.1 ) )' > $(SYSROOT)/libm.so
	ln -sf libgcc_s.so.1 $(SYSROOT)/libgcc_s.so
	echo 'GROUP ( libc.so.6 libc_nonshared.a AS_NEEDED ( ld-linux-aarch64.so.1 ) )' > $(SYSROOT)/libc.so

# The device has no Rubber Band, so it is linked into the binary.
$(SYSROOT)/librubberband.a:
	mkdir -p $(OUT)/src $(SYSROOT)
	curl -sSfo $(OUT)/src/$(RUBBERBAND).tar.bz2 https://breakfastquay.com/files/releases/$(RUBBERBAND).tar.bz2
	echo "$(RUBBERBAND_SHA256)  $(OUT)/src/$(RUBBERBAND).tar.bz2" | sha256sum -c
	tar xjf $(OUT)/src/$(RUBBERBAND).tar.bz2 -C $(OUT)/src
	$(CROSS)-g++ -O3 -mcpu=cortex-a55 -ffast-math -DNDEBUG \
		-c $(OUT)/src/$(RUBBERBAND)/single/RubberBandSingle.cpp -o $(OUT)/src/rubberband.o
	$(CROSS)-ar rcs $@ $(OUT)/src/rubberband.o

handheld: export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER = $(CROSS)-gcc
handheld: export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS = -C target-cpu=cortex-a55 -L $(SYSROOT) -C link-arg=-B$(SYSROOT) -C link-arg=-l:libstdc++.a -C link-arg=-lm -C link-arg=-lgcc
handheld: $(SYSROOT)/librubberband.a
	cargo build --release --target $(TARGET) --no-default-features --features sdl-host
	$(CROSS)-strip -o $(OUT)/songpractice $(BINARY)
	@ls -lh $(OUT)/songpractice

# The folder that the Store unpacks.
handheld-app: handheld
	rm -rf $(OUT)/app $(ZIP)
	mkdir -p $(APP)
	cp $(OUT)/songpractice handheld/launch.sh handheld/app.json assets/fonts/Lato-OFL.txt $(APP)/
	rsvg-convert -w 512 -h 512 assets/icon.svg -o $(APP)/songpractice.png
	cd $(OUT)/app && zip -rq ../$(notdir $(ZIP)) songpractice

# The Store installs the zip from a catalog that lists only this app, and puts it on
# the Apps shelf. Songs and settings are outside the folder it replaces.
handheld-deploy: handheld-app
	$(NEED_HANDHELD)
	ssh $(HANDHELD) 'rm -rf $(DEVICE_TMP) && mkdir -p $(DEVICE_TMP)'
	scp -Oq $(ZIP) $(HANDHELD):$(DEVICE_TMP)/songpractice.zip
	printf '{"schema":1,"apps":[{"id":"songpractice","name":"Song Practice","release":{"url":"file://%s/songpractice.zip","version":"%s","sha256":"%s"}}]}' \
		$(DEVICE_TMP) $(VERSION) $$(sha256sum $(ZIP) | cut -d" " -f1) \
		| ssh $(HANDHELD) 'cat > $(DEVICE_TMP)/catalog.json; $(STORE) install songpractice --version $(VERSION); status=$$?; rm -rf $(DEVICE_TMP); exit $$status'

# Converts the charts that match SONGS and their recordings, and adds them to the device.
handheld-songs:
	$(NEED_HANDHELD)
	mkdir -p $(OUT)
	python3 handheld/convert_songs.py $(OUT)/songs $(SONGS) > $(OUT)/songs.list
	ssh $(HANDHELD) 'mkdir -p $(DEVICE_SONGS)'
	xargs -0 sh -c 'scp -Oq "$$@" $(HANDHELD):$(DEVICE_SONGS)/' sh < $(OUT)/songs.list
