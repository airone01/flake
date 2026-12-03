# feature: offload builds to the servers (see mods/srv/builder.nix)
{
  config,
  mainUser,
  ...
}: let
  # Builds are started by the root nix-daemon, so the key must be usable
  # without an agent or passphrase.
  sshKey = "${config.users.users.${mainUser}.home}/.ssh/id_ed25519";

  mkBuilder = {
    hostName,
    systems,
    maxJobs,
    speedFactor,
    supportedFeatures,
    publicHostKey,
  }: {
    inherit hostName systems maxJobs speedFactor supportedFeatures sshKey publicHostKey;
    protocol = "ssh-ng";
    sshUser = "nix-ssh";
  };
in {
  nix = {
    distributedBuilds = true;
    settings.builders-use-substitutes = true;

    buildMachines = map mkBuilder [
      {
        hostName = "air1.one"; # hercules
        systems = ["aarch64-linux"];
        maxJobs = 4;
        speedFactor = 1;
        supportedFeatures = ["benchmark" "big-parallel" "kvm" "nixos-test"];
        # pins the host key, so root's known_hosts isn't needed
        # `base64 -w0 /etc/ssh/ssh_host_ed25519_key.pub`
        publicHostKey = "c3NoLWVkMjU1MTkgQUFBQUMzTnphQzFsWkRJMU5URTVBQUFBSUdvVGt5UGpmODd1OEltWGVlaFhjWktkL0FIckFpdkNHdnk4RHF1MmNXMXcgcm9vdEBoZXJjdWxlcwo=";
      }
      {
        hostName = "cetus.gotdns.ch"; # cetus
        systems = ["x86_64-linux"];
        maxJobs = 16;
        speedFactor = 2;
        supportedFeatures = ["benchmark" "big-parallel" "kvm" "nixos-test"];
        publicHostKey = "c3NoLWVkMjU1MTkgQUFBQUMzTnphQzFsWkRJMU5URTVBQUFBSUI3VWw4S3FKVWN3dkhhcC9LTC91OUxldkxzK2kwWlNibDVzS3pSeTVVQXQgcm9vdEBjZXR1cwo=";
      }
    ];
  };
}
