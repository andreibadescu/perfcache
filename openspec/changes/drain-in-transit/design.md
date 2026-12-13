# Design: answer requests still in transit when draining

- **Quiet period.** After shutdown starts, each connection reads with a 250 ms
  timeout. New bytes are decoded and answered as usual, and the timer restarts. A
  timeout, end of stream or a read error ends the connection after the requests
  already decoded are answered. 250 ms is long enough for bytes held back by TCP
  flow control on one machine or a LAN, and short enough that idle connections do
  not slow a rollout. It is a constant, not a setting, until a deployment needs
  another value.
- **Bound.** A client that keeps sending would hold its connection open. The drain
  timeout (`--drain-timeout`, default 10 s) still closes every connection, so
  shutdown time stays bounded.
- **Recovery.** No state changes. A request that arrives after its connection
  closed gets a closed connection, which clients already handle by reconnecting.
