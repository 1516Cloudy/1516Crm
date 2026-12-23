FROM rust:1.85.1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY templates/ templates/
COPY assets/ assets/
COPY migrations/ migrations/
RUN cargo build --locked --release --bin crm1516

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/crm1516 /usr/local/bin/crm1516
USER 10001:10001
ENV BIND_ADDR=0.0.0.0:15160
EXPOSE 15160
STOPSIGNAL SIGINT
ENTRYPOINT ["/usr/local/bin/crm1516"]
