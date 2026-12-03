# feature: niri desktop environment
{
  lib,
  mainUser,
  pkgs,
  ...
}: {
  environment.sessionVariables = {
    NIXOS_OZONE_WL = "1";
    MOZ_ENABLE_WAYLAND = "1";
    XDG_CURRENT_DESKTOP = "niri";
    XDG_SESSION_TYPE = "wayland";
    ELECTRON_OZONE_PLATFORM_HINT = "auto";
  };

  programs.niri = {
    enable = true;
    package = lib.mkDefault pkgs.niri;
  };

  services = {
    upower.enable = true;
    power-profiles-daemon.enable = true;

    udev.packages = [pkgs.brightnessctl];
  };

  xdg.portal = {
    enable = true;
    extraPortals = with pkgs; [
      xdg-desktop-portal-gnome
      xdg-desktop-portal-gtk
    ];
    config = {
      common = {
        default = ["gtk"];
      };
      niri = lib.mkForce {
        default = ["gtk"];
        "org.freedesktop.impl.portal.ScreenCast" = ["gnome"];
        "org.freedesktop.impl.portal.Screenshot" = ["gnome"];
      };
    };
  };

  environment.systemPackages = with pkgs; [
    noctalia
    xwayland-satellite
    brightnessctl
    playerctl
    pamixer
    wl-clipboard
    rofi
    thunar
    yazi
    firefox
  ];

  users.users.${mainUser}.extraGroups = ["video"];
}
