+++
title = "Network Topology"
date = 2026-12-23
template = "network.html"
+++

If anyone cares, I own some servers, which I use for configuring network for
fun.

My machines are spread around France and Germany, and they all talk to each
other over a small mesh of WireGuard tunnels. That mesh is also my own little
corner of [DN42](https://dn42.dev/).

## Storytime

I started getting interested in networking in Uni. Back then, I had to comply to
my ISP rotating my public IPv4 all the time. They wouldn't give me a static one.
This was troublesome as I'd been getting into setting up my
[*Arr](https://wiki.servarr.com/) services on old computers in my room with
Proxmox, and I had a hard time accessing them. This lead me to listen thoroughly
in networking classes, and even asking recommendations and troubleshooting my
problems with my net teacher after class (yes, they really allocated valuable
time outside class to teach a random student - thank you, teacher, I'll never
forget that!). Since then, I've switched ISPs multiple times, found out about a
cool little project called Nix, and then DN42.

Here's an interactive map of my network setup across my machines.

{{ <netmap /> }}

## Machines

- **Hercules** in Marseille is the current main hub. It has a fixed public
  address and no NAT. Every other machine can dial it. Most of the services I
  host (including this website) are served from it. They either run on Hercules,
  or are forwarded through the Traefik instance and the WG tunnels.
- **Cetus** and **Lyra** live in my garage in Lyon, on the same home network.
- **Crux** (Gravelines) and **Caelum** (Frankfurt) are small VPS, my entry
  points into DN42. They happen to share a private network: the provider gave me
  my own internal range across both, so the tunnel between them goes over that
  instead of the internet.
- There's also my laptop with which I roam around. It dials Hercules from
  wherever it is and keeps me connected to my network, wherever I'm at.

## Listening Services

Every machine gets exactly one stable IPv4 and one IPv6 address out of my DN42
allocation. The is meant for the loopback interface, not for any tunnel, so it
stays the same whichever path the traffic ends up taking. Services and configs
only ever point at those addresses, and every machine can reach every other one
by name under `r1.dn42`. Best case routing is the job of Babel, see below.

## Routing

Each blue line on the map is one
[point-to-point WireGuard tunnel](https://www.procustodibus.com/blog/2020/11/wireguard-point-to-point-config/).
On top of them runs [Babel](https://www.irif.fr/~jch/software/babel/), a
convenient routing protocol for exactly this kind of messy network. It measures
how fast each tunnel is and picks the quickest path. Ideally, this is dialing
the other hosts on the same subnet, when available. Otherwise, Babel routes
through WireGuard tunnels that are themselves routed through the clearnet.

Only the _routers_ pass on traffic for other machines. The other hosts only
announce themselves, so nothing should ever get routed through my homelab or
laptop by accident. I could make my laptop a router as well, but meh.

Since a packet can come in on another tunnel than the one it left by (like it
can in the clearnet from what I understand), the firewalls can't really trust
"which tunnel did this come from". They check the **source address** instead. A
router only accepts a packet from a host if it comes from that host's own
addresses, so no machine can pass for another one.

## DN42

> [!IMPORTANT]
>
> - All things related to me in the registry are pre/postfixed
>   [`LSTR`](<https://signalis.wiki.gg/wiki/Elster_(LSTR-S2301)>).
> - I'm maintainer `LSTR-MNT`, person `LSTR-DN42`
> - AS: `AS4242421134`
> - Ranges: `172.20.0.0/14`, `fd00::/8`
> - `r1.dn42`: Soon&trade;

The routers talk BGP to each other. This is through iBGP, where everyone talks
with everyone, carried over the mesh. Whatever one router learns from its DN42
peers, the others should learn from it too. Each router then sends DN42 traffic
out through whichever exit BGP likes best. This is to avoid everything going
through a main hub like it was when I only had Hercules and Cetus. This is one
of the reasons I set up Crux and Caelum.

The routers announce my ranges to DN42, and announce DN42's ranges (see above)
to the rest of the mesh through Babel. So any of my machines should be able to
reach DN42. On the routers, both sets of ranges also exist as "unreachable"
routes. This should ensure an address nobody has gets dropped right there,
instead of leaking out to the clearnet.

The orange lines are the peerings with other DN42 networks. Each peer, once I
have negociate connections and the fun starts, should get its own WireGuard
tunnel and BGP session on Crux, Caelum, or Hercules.

## The Flake

The whole thing (machines, tunnels, addresses, which ones are routers) is
described in a single file in my [Nix flake](https://github.com/airone01/flake).
The tunnels, Babel and BGP configs, and firewall rules are all generated from
it. There's also a VM test that builds a small mesh with a fake DN42 peer and
checks the routing and firewalls. Shouldn't be too hard to ad machines, as it
wasn't that hard for Crux and Caelum.

If you want to peer with me, know that the public WG key used by my hosts to
connect will be public on this Flake, on GitHub. This is non-negotiable, as I
want to keep my configurations public. If you're schizo enough to really want to
hide the pubkey, I can always do it like I hide all my secrets using
[sops](https://github.com/Mic92/sops-nix).
