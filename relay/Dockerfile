FROM --platform=$BUILDPLATFORM golang:1.27.5-bookworm AS build
ARG TARGETOS
ARG TARGETARCH
ARG RELAY_VERSION=dev
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY cmd/ cmd/
COPY internal/ internal/
RUN CGO_ENABLED=0 GOOS=${TARGETOS:-linux} GOARCH=${TARGETARCH:-amd64} \
    go build -trimpath -ldflags="-s -w -X main.version=${RELAY_VERSION}" -o /relayd ./cmd/relayd && \
    install -d -m 0700 -o 10001 -g 10001 /data/state /data/admin

FROM scratch
ARG RELAY_VERSION=dev
LABEL org.opencontainers.image.title="peno-relay" \
      org.opencontainers.image.version="${RELAY_VERSION}" \
      org.opencontainers.image.source="https://github.com/peno-app/peno"
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /relayd /relayd
COPY --from=build --chown=10001:10001 /data /data
COPY deploy/container.json /etc/relay.json
USER 10001:10001
WORKDIR /data
ENTRYPOINT ["/relayd", "-config", "/etc/relay.json"]
