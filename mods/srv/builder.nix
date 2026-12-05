# feature: remote Nix builder, reachable over the main sshd
# Creates a `nix-ssh` user that can only run `nix-daemon --stdio`.
# `trusted` makes it a trusted-user (needed to upload unsigned build inputs),
# which is effectively root: only list keys of machines you fully trust.
{
  nix.sshServe = {
    enable = true;
    protocol = "ssh-ng";
    write = true;
    trusted = true;
    keys = [
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILrsNjp641wst+zLOMlTFqQTIEUi08D5yM3AKp5+LpYL r1@cassiopeia"
      # cetus' host key, used by its nix-daemon (see hosts/cetus)
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB7Ul8KqJUcwvHap/KL/u9LevLs+i0ZSbl5sKzRy5UAt root@cetus"
    ];
  };
}
