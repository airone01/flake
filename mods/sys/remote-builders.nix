# feature: offload builds to the servers (see mods/srv/builder.nix)
# The host itself is skipped, so servers can import this too.
{
  # Builds are started by the root nix-daemon, so the key must be usable
  # without an agent or passphrase. Defaults to the main user's key.
  sshKey ? null,
}: {
  config,
  lib,
  mainUser,
  ...
}: let
  key =
    if sshKey != null
    then sshKey
    else "${config.users.users.${mainUser}.home}/.ssh/id_ed25519";

  machines = {
    hercules = {
      hostName = "air1.one";
      systems = ["aarch64-linux"];
      maxJobs = 4;
      speedFactor = 1;
      # pins the host key, so root's known_hosts isn't needed
      # `base64 -w0 /etc/ssh/ssh_host_ed25519_key.pub`
      publicHostKey = "c3NoLWVkMjU1MTkgQUFBQUMzTnphQzFsWkRJMU5URTVBQUFBSUdvVGt5UGpmODd1OEltWGVlaFhjWktkL0FIckFpdkNHdnk4RHF1MmNXMXcgcm9vdEBoZXJjdWxlcwo=";
    };
    cetus = {
      # over the mesh: Cetus has no fixed public address
      hostName = (import ../net/mesh/registry.nix).nodes.cetus.ipv4;
      systems = ["x86_64-linux"];
      maxJobs = 16;
      speedFactor = 2;
      publicHostKey = "c3NoLWVkMjU1MTkgQUFBQUMzTnphQzFsWkRJMU5URTVBQUFBSUI3VWw4S3FKVWN3dkhhcC9LTC91OUxldkxzK2kwWlNibDVzS3pSeTVVQXQgcm9vdEBjZXR1cwo=";
    };
  };

  mkBuilder = machine:
    machine
    // {
      sshKey = key;
      protocol = "ssh-ng";
      sshUser = "nix-ssh";
      supportedFeatures = ["benchmark" "big-parallel" "kvm" "nixos-test"];
    };
in {
  nix = {
    distributedBuilds = true;
    settings.builders-use-substitutes = true;

    buildMachines =
      map mkBuilder (lib.attrValues
        (lib.filterAttrs (name: _: name != config.networking.hostName) machines));
  };
}
