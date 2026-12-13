# Answer requests still in transit when draining

Follows `l2-server-and-coherence`, whose repair rounds are used up.

## Why

On SIGTERM each connection reads only what is already in its socket buffer, then
stops. A batch larger than the socket buffers is partly still on its way from the
client, so those requests get no reply although the client already sent them. The
drain test failed 1 in 30 runs in the development container and once in the lab.

## Who benefits

- Applications that restart or roll the server: requests they already sent are
  answered instead of failing with a closed connection.

## What changes

- While draining, a connection keeps reading until it has received nothing for a
  quiet period of 250 ms or the client closes, still bounded by `--drain-timeout`.
- A test that reproduces the failure every time, and README wording that says
  what the server waits for.

## Observable outcome

Requests that arrive during the drain, up to 250 ms after the previous ones, are
answered. Idle connections close about 250 ms after SIGTERM.

## Out of scope

A configurable quiet period, client-side retries and draining invalidation pushes.
