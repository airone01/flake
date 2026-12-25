# feature: Samba file share on Cetus
# Should be reachable via LAN only.
#
# Shares one directory under /data/media to a single dedicated user. That
# user's SMB password is kept in sops and is separate from any system login
# password; the account has no shell and can't log in to the machine. smbd
# binds to the LAN NIC (eno1) only, and the firewall opens TCP 445 to
# 192.168.1.0/24 on eno1 only, so the mesh and the WAN can't reach it.
#
# Setup:
#   1. Point `sharePath` at the directory you want to expose, and make sure
#      the `${smbUser}` user may read/write it, e.g. on Cetus:
#        chown -R ${smbUser}:${smbUser} <that directory>
#   2. `sops secrets/samba.yaml` with:
#        samba:
#          ${smbUser}_password: <the share password>
#   3. Rebuild, then connect from the LAN as user `${smbUser}`:
#        smb://cetus/${shareName}   (or \\cetus\${shareName} on Windows)
{
  config,
  pkgs,
  ...
}: let
  smbUser = "larickette";
  shareName = "rickette";
  sharePath = "/data/media/rickette";
  readOnly = false;
  lan = "192.168.1.0/24";
  passwordSecret = "samba/${smbUser}_password";
in {
  # loginless user
  users.groups.${smbUser} = {};
  users.users.${smbUser} = {
    isSystemUser = true;
    group = smbUser;
    description = "Samba ${shareName} share user";
  };

  services.samba = {
    enable = true;
    openFirewall = false;
    nmbd.enable = false;
    settings = {
      global = {
        "workgroup" = "WORKGROUP";
        "server string" = "cetus";
        "security" = "user";
        "map to guest" = "never";
        "server min protocol" = "SMB3";
        "interfaces" = "lo eno1"; # no mesh, only LAN NIC
        "bind interfaces only" = "yes";
        # Belt-and-braces on top of the firewall rule below.
        "hosts allow" = "${lan} 127.0.0.1";
        "hosts deny" = "0.0.0.0/0";
      };
      ${shareName} = {
        "path" = sharePath;
        "comment" = shareName;
        "browseable" = "yes";
        "read only" =
          if readOnly
          then "yes"
          else "no";
        "valid users" = smbUser;
        "force user" = smbUser;
        "force group" = smbUser;
        "create mask" = "0664";
        "directory mask" = "0775";
      };
    };
  };

  networking.firewall = {
    extraCommands = ''
      iptables -A nixos-fw -i eno1 -s ${lan} -p tcp --dport 445 -j nixos-fw-accept
    '';
    extraStopCommands = ''
      iptables -D nixos-fw -i eno1 -s ${lan} -p tcp --dport 445 -j nixos-fw-accept || true
    '';
  };

  sops.secrets.${passwordSecret}.sopsFile = ../../secrets/samba.yaml;

  systemd.services.samba-set-password = {
    description = "Set the Samba password for ${smbUser} from sops";
    wantedBy = ["multi-user.target"];
    requiredBy = ["samba-smbd.service"];
    before = ["samba-smbd.service"];
    after = ["systemd-tmpfiles-setup.service"]; # /var/lib/samba/private exists
    path = [pkgs.samba];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
    };
    script = ''
      set -eu
      pw=$(cat ${config.sops.secrets.${passwordSecret}.path})
      if pdbedit -L 2>/dev/null | grep -q '^${smbUser}:'; then
        printf '%s\n%s\n' "$pw" "$pw" | smbpasswd -s ${smbUser}
      else
        printf '%s\n%s\n' "$pw" "$pw" | smbpasswd -s -a ${smbUser}
      fi
    '';
  };
}
