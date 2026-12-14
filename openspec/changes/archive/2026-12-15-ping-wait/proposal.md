# Ping until the server answers

## Why

Scripts, the docs and Kubernetes users start a server and then use it at once.
Right after `helm install --wait`, a client pod was refused because kube-proxy
had not yet routed the new Service (reproduced on kind with v0.1.0), and the
docs wait with `until perfcache ping …; do sleep 0.1; done`, which needs a shell
the image does not have. A command that waits for the server makes these steps
one line and reliable.

## Who benefits

Operators and readers following the install commands, and scripts and tests
that start a server.

## What changes

- `perfcache ping --wait DURATION` retries the connection and the ping until the
  server replies or DURATION has passed, then exits 0 with the round trip as now,
  or 3 with the last error. Without `--wait`, ping is unchanged.
- The docs, the Deploy page and `scripts/kind-test` use it instead of shell loops
  and retries.
- The version becomes 0.1.1 for the release that ships it.

## Out of scope

Waiting in the other subcommands; retries inside the library client, which
already reconnects on its own.
