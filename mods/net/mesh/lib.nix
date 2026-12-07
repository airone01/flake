# Pure helpers over the registry, shared by the mesh module and by service
# modules that open ports to the mesh.
{
  lib,
  registry ? import ./registry.nix,
}: let
  inherit (registry) nodes links;

  hasKey = name: nodes.${name}.publicKey != null;
  ready = l: hasKey l.from && hasKey l.to;
  touches = host: l: l.from == host || l.to == host;

  # A link as seen from one of its ends.
  view = host: l: let
    dialer = l.from == host;
    peer =
      if dialer
      then l.to
      else l.from;
  in {
    inherit peer;
    ifname = "wg-${peer}";
    listenPort =
      if dialer
      then null
      else l.port;
    endpoint =
      if dialer
      then "${nodes.${l.to}.endpoint}:${toString l.port}"
      else null;
    cost = l.cost or 96;
    mtu = l.mtu or null;
  };
in rec {
  inherit nodes;

  # Links of `host` that can come up (both keys known).
  linksOf = host: map (view host) (lib.filter (l: touches host l && ready l) links);

  # Links of `host` waiting for a public key.
  pendingLinksOf = host: lib.filter (l: touches host l && !(ready l)) links;

  interfacesOf = host: map (l: l.ifname) (linksOf host);

  # Opens TCP ports to the mesh only, never to future DN42 peers:
  #   networking.firewall.interfaces = mesh.allowTCP config.networking.hostName [port];
  allowTCP = host: ports:
    lib.genAttrs (interfacesOf host) (_: {allowedTCPPorts = ports;});
}
