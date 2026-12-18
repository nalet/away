# syntax=docker/dockerfile:1
# The NVIDIA container runtime supplies the matching driver libraries at run time.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS base
RUN apt-get update && apt-get install -y --no-install-recommends libavcodec61 libswscale8 \
 && rm -rf /var/lib/apt/lists/*

FROM base AS compiler
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev libavcodec-dev libswscale-dev
COPY encoder.c .
RUN gcc -O2 -Wall -Wextra -Werror -std=c11 -D_FORTIFY_SOURCE=3 -fstack-protector-strong \
    -fPIE -pie -Wl,-z,relro,-z,now -o /encoder encoder.c -lavcodec -lavutil -lswscale

FROM base
COPY --from=compiler /encoder /usr/local/bin/away-video
ENV NVIDIA_DRIVER_CAPABILITIES=compute,video,utility CUDA_CACHE_DISABLE=1
USER 65532:65532
RUN ["/usr/local/bin/away-video", "--check"]
ENTRYPOINT ["/usr/local/bin/away-video"]
