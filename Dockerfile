FROM python:3.13-slim-bookworm

ARG VERSION=1.0.1
LABEL org.opencontainers.image.title="Rowforge" \
      org.opencontainers.image.description="Local-first, offline, deterministic data workbench CLI (Rust + Apache Arrow)" \
      org.opencontainers.image.source="https://github.com/ardenpratamamaskuri404/Rowforge" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${VERSION}"

WORKDIR /tmp/pkg
COPY rowforge-*linux*.whl ./
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && rm -rf /var/lib/apt/lists/* \
    && pip install --no-cache-dir ./rowforge-*linux*.whl \
    && pip uninstall -y pip setuptools wheel \
    && rm -rf /tmp/pkg /root/.cache /usr/local/lib/python3.*/ensurepip \
    && rowforge version \
    && useradd --create-home --uid 10001 rowforge \
    && mkdir -p /workspace \
    && chown -R rowforge:rowforge /workspace

USER rowforge
WORKDIR /workspace
ENTRYPOINT ["rowforge"]
CMD ["--help"]
