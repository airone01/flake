# feature: TierHive VPS (Caelum, Crux)
# Not using ssh.nix, as it's too big. Also the provider's nix config gives a
# smaller system which is a good idea for the limited disk size
{lib, ...}: {
  imports = [./tierhive-provider.nix];

  # Keep in mind cloud-init drops in sshd_config.d.
  services.openssh.settings = {
    PermitRootLogin = lib.mkForce "prohibit-password";
    PasswordAuthentication = lib.mkForce false;
  };

  # Small disk so auto cleanup with 2 gens
  programs.nh.clean = {
    enable = true;
    dates = "daily";
    extraArgs = lib.mkForce "--keep 2";
  };
}
