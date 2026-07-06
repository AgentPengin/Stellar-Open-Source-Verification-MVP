# Pinned, reproducible build image for the hello-soroban sample contract.
#
# The whole point of SEP-58 rebuild verification is reproducibility: the same
# source + the same image must always produce the same .wasm (same SHA-256).
# We therefore pin the Rust toolchain version explicitly and add the wasm target.
#
# Build this image once and give it a stable tag, e.g.:
#   docker build -f examples/hello-soroban/build-image.Dockerfile -t hello-soroban-builder:1 examples/hello-soroban
#
# The verification request then sets sep58_metadata.bldimg = "hello-soroban-builder:1"
# and the worker runs the build command inside it.

FROM rust:1.88.0-bookworm

# Rust 1.84+ Soroban contracts must use the WebAssembly 1.0-compatible target.
RUN rustup target add wasm32v1-none

# A predictable working directory. The worker mounts the checked-out source at
# /workspace and runs the build command there.
WORKDIR /workspace
