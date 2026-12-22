# Homelab

## Intent

- The desktop is not a node of the homelab cluster. Its one role there is the
  NFS export `/srv/moneymachine/mirror`, where the cluster's live recorders and
  ledgers are copied (the Homelab repo's `docs/moneymachine.md`): read-write,
  to the three homelab nodes only, every client squashed to `kevin`. It is the
  recordings' only copy.
- The nodes reach it over the wired LAN (`enp4s0`, a DHCP reservation for
  `192.168.8.131`) when at the apartment, or directly by node Tailscale IP
  (`100.126.146.120` on `tailscale0`) when away. Never use the Brume's subnet
  route for NFS: the export admits the nodes' own addresses, so their traffic
  must arrive without NAT.
- From the desktop, prefer the wired LAN for homelab addresses and use the
  Brume's Tailscale subnet route when away.

## Quirks

### Tailscale's subnet route shadows the wired LAN
Route metrics alone cannot keep NFS replies on Ethernet: Tailscale looks up
`192.168.8.0/24` before Linux checks `main`. Checking `main` first without
suppressing broader routes would let a default gateway on an unrelated
network swallow homelab traffic.
