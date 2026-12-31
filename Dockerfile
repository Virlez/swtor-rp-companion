FROM rust:1.98-slim-bookworm AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
RUN cargo build --locked --release --no-default-features --features server --bin nexus-server

FROM debian:bookworm-slim
RUN mkdir /data && chown 10001:10001 /data
COPY --from=build /build/target/release/nexus-server /usr/local/bin/nexus-server
ENV NEXUS_DATA=/data PORT=8765
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/nexus-server"]
