FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
  ca-certificates \
  curl \
  && rm -rf /var/lib/apt/lists/*

COPY tas-media-proxy /usr/local/bin/tas-media-proxy
RUN chmod +x /usr/local/bin/tas-media-proxy

ENV BIND="0.0.0.0:80"
ENV ALLOW_UNSIGNED="1"

EXPOSE 80

CMD ["/usr/local/bin/tas-media-proxy"]
