FROM node:26-trixie-slim@sha256:d1bc497dd8ceb2b022365a924f667bca16d1cfe64079911ede70f426a8346818
RUN apt-get update && apt-get install -y --no-install-recommends chromium fonts-liberation ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /opt/viewer
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --ignore-scripts --no-audit --no-fund
COPY viewer.js input.js pinned.js ./
ENV AWAY_CHROMIUM=/usr/bin/chromium HOME=/tmp
USER 65532:65532
CMD ["node","viewer.js"]
