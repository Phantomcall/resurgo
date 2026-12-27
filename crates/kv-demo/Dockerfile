# The demo service as a container image (B3). .github/workflows/image.yml publishes it from main.
# To build it yourself, from the root of the repository:
#
#   docker build -f crates/kv-demo/Dockerfile -t resurgo-kv-demo .
#
# Alpine, because virtax already boots machines from python:3.13-alpine in our tests.
FROM rust:1.100-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p resurgo-kv-demo

FROM alpine:3.22
COPY --from=build /src/target/release/kv-demo /usr/local/bin/kv-demo
# The writes are kept on the boot disk. Don't add a disk while the machine is protected (virtax issue #2058).
ENV KV_DEMO_LISTEN=0.0.0.0:8080 KV_DEMO_DATA=/var/lib/kv-demo
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/kv-demo"]
