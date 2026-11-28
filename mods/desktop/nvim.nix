# feature: NeoVim IDE using NVF
{pkgs, ...}: {
  environment = {
    systemPackages = with pkgs; [nvim-full];

    sessionVariables = {
      EDITOR = "nvim";
      VISUAL = "nvim";
    };
  };
}
