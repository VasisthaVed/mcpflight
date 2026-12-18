# syntax=docker/dockerfile:1
# mcpflight in a container: `docker run --rm -i mcpflight wrap -- <server>`.
# The capture store lives under /data - mount it to keep sessions.
FROM rust:1.89-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked

FROM debian:bookworm-slim
COPY --from=build /src/target/release/mcpflight /usr/local/bin/mcpflight
ENV MCPFLIGHT_HOME=/data
VOLUME ["/data"]
ENTRYPOINT ["mcpflight"]
CMD ["--help"]
