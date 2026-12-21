FROM golang:1.27.5-bookworm AS build
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY cmd/ cmd/
COPY internal/ internal/
RUN CGO_ENABLED=0 go build -trimpath -ldflags='-s -w' -o /relayd ./cmd/relayd && \
    install -d -m 0700 -o 10001 -g 10001 /data/state /data/admin

FROM scratch
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /relayd /relayd
COPY --from=build --chown=10001:10001 /data /data
COPY deploy/container.json /etc/relay.json
USER 10001:10001
WORKDIR /data
ENTRYPOINT ["/relayd", "-config", "/etc/relay.json"]
