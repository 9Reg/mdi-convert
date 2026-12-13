# The probe's program, veraPDF and poppler in one image, so that a PDF of a real file never leaves the
# container that made it.
FROM rust:1.98.1-bookworm AS build
WORKDIR /w
RUN rustup -q target add "$(uname -m)-unknown-linux-musl"
COPY . .
RUN cd probes/pdf-check && cargo build -q --release --target "$(uname -m)-unknown-linux-musl" \
	&& cp target/*/release/pdf-check /pdf-check

# veraPDF 1.30.4.
FROM verapdf/cli@sha256:c2ac9448973a56acd833c81441e38d2dca58ea26a2ce1621e9a32e85d3d2728f
USER root
RUN apk add -q --no-cache poppler-utils
COPY --from=build /pdf-check /pdf-check
ENTRYPOINT ["/pdf-check"]
