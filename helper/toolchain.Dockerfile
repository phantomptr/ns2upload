# The image the console programs are built in: devkitPro's Switch toolchain with ouncebrew's Switch 2 devkit in it.
#   make toolchain
FROM docker.io/devkitpro/devkita64:20260219
ADD --checksum=sha256:398bb252a3af02f5f5f5f0bfbf0dd32ee1ba331745922f1f8cae6bfced902270 \
	https://github.com/ouncebrew/ounce-devkit/releases/download/devkit-20261115/ounce-devkit-20261115.tar.xz /tmp/devkit.tar.xz
RUN tar -xJf /tmp/devkit.tar.xz -C /opt/devkitpro && rm /tmp/devkit.tar.xz
