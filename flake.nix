{
  description = "Knit: your phone and your computer as one";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # The crates need a newer Rust than nixpkgs may have (rust-version in Cargo.toml).
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system:
        f (import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; }));
    in
    {
      packages = forAll (pkgs:
        let
          lib = pkgs.lib;
          rust = pkgs.rust-bin.stable.latest.minimal;
          platform = pkgs.makeRustPlatform { cargo = rust; rustc = rust; };
          # Only what the two crates build from.
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [ ./protocol/klink-protocol ./desktop/klink/Cargo.toml ./desktop/klink/Cargo.lock ./desktop/klink/src ./desktop/knit/Cargo.toml ./desktop/knit/Cargo.lock ./desktop/knit/src ./desktop/knit/assets ];
          };
          # The tools klink runs: adb and scrcpy (mirror, camera), clipboard, notifications, sound, files.
          tools = with pkgs; [ android-tools scrcpy wl-clipboard xclip libnotify pulseaudio sshfs wtype gst_all_1.gstreamer ];
          # The second monitor's picture: PipeWire in, H.264 out.
          gst = with pkgs; [ gst_all_1.gstreamer gst_all_1.gst-plugins-base gst_all_1.gst-plugins-bad gst_all_1.gst-plugins-ugly pipewire ];
          # What the window loads at run time: OpenGL and the Wayland or X11 libraries.
          gui = with pkgs; [ libGL libxkbcommon wayland libx11 libxcursor libxi libxrandr ];
          crate = dir: extra: platform.buildRustPackage ({
            inherit src;
            version = "0.2.0";
            buildAndTestSubdir = dir;
            cargoRoot = dir;
            cargoLock.lockFile = ./${dir}/Cargo.lock;
            doCheck = false; # the tests need a network and a home folder
            nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
          } // extra);
          klink = crate "desktop/klink" {
            pname = "klink";
            postFixup = "wrapProgram $out/bin/klink --prefix PATH : ${lib.makeBinPath tools} --prefix GST_PLUGIN_SYSTEM_PATH_1_0 : ${lib.makeSearchPathOutput "out" "lib/gstreamer-1.0" gst}";
          };
          knit = crate "desktop/knit" {
            pname = "knit";
            # knit-cli is for Windows; `knit <command>` runs klink.
            postFixup = "rm -f $out/bin/knit-cli; wrapProgram $out/bin/knit --suffix PATH : ${klink}/bin --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath gui}";
          };
        in
        {
          inherit klink knit;
          default = pkgs.symlinkJoin {
            name = "knit-0.2.0";
            paths = [ klink knit ];
            postBuild = ''
              install -Dm644 ${./desktop/klink.svg} $out/share/icons/hicolor/scalable/apps/klink.svg
              install -Dm644 ${./desktop/io.github.l41n_pr0t0.klink.desktop} $out/share/applications/io.github.l41n_pr0t0.klink.desktop
            '';
          };
        });

      # NixOS: programs.knit.enable = true;
      nixosModules.default = { config, lib, pkgs, ... }:
        let cfg = config.programs.knit; in
        {
          options.programs.knit = {
            enable = lib.mkEnableOption "Knit, the phone link";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
            };
            openFirewall = lib.mkOption {
              type = lib.types.bool;
              default = true;
              description = "Open UDP and TCP 1714-1764, which the phone link uses.";
            };
          };
          config = lib.mkIf cfg.enable {
            environment.systemPackages = [ cfg.package ];
            # The tray icon at every graphical login (XDG autostart).
            environment.etc."xdg/autostart/io.github.l41n_pr0t0.klink-tray.desktop".text = ''
              [Desktop Entry]
              Type=Application
              Name=Knit tray
              Exec=${cfg.package}/bin/knit --tray
              Icon=klink
            '';
            systemd.user.services.klink = {
              description = "Knit: phone and computer link";
              wantedBy = [ "default.target" ];
              after = [ "network-online.target" "graphical-session.target" ];
              serviceConfig = {
                ExecStart = "${cfg.package}/bin/klink --control %t/klink.sock";
                # Events go out on the control socket; printed, they would put copied text and contacts in the system log.
                StandardOutput = "null";
                StandardError = "journal";
                Restart = "on-failure";
                RestartSec = 5;
              };
            };
            networking.firewall = lib.mkIf cfg.openFirewall {
              allowedTCPPortRanges = [{ from = 1714; to = 1764; }];
              allowedUDPPortRanges = [{ from = 1714; to = 1764; }];
            };
          };
        };
    };
}
