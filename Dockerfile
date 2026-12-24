# NS2Upload's engine for a home server or NAS (docs/DEVELOPMENT.md, "In Docker").
FROM rust:1-slim AS build
WORKDIR /src
COPY engine/ engine/
RUN cargo build --release --manifest-path engine/Cargo.toml -p ns2-engine --locked

FROM debian:stable-slim
RUN useradd --uid 1000 --create-home ns2 && install -d -o ns2 /state /backups
COPY --from=build /src/engine/target/release/ns2upload /usr/local/bin/ns2upload
USER ns2
ENV NS2UPLOAD_BACKUPS=/backups
VOLUME ["/state", "/backups"]
EXPOSE 19410
STOPSIGNAL SIGINT
# Reachable from the network by nature, so always with the key: `docker logs` shows the link.
ENTRYPOINT ["ns2upload", "--state", "/state", "--lan", "--no-open"]
