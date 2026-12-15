# Install

## Prebuilt packages

Linux x86_64 packages run on any distribution with glibc 2.28 or newer
(RHEL / AlmaLinux 8, Debian 10, Ubuntu 20.04 and later). Each one adds draw
to the application launcher with its icon.

| Package | Install | Remove |
|---------|---------|--------|
| `draw-<version>-1.x86_64.rpm` | `sudo dnf install ./draw-*.rpm` | `sudo dnf remove draw` |
| `draw_<version>-1_amd64.deb` | `sudo apt install ./draw_*.deb` | `sudo apt remove draw` |
| `draw-<version>-x86_64.flatpak` | `flatpak install --user ./draw-*.flatpak` | `flatpak uninstall io.github.UmBender.draw` |
| `draw-<version>-x86_64-linux.tar.gz` | `tar xzf draw-*.tar.gz && draw-*/install.sh` | `draw-*/install.sh --uninstall` |

The `.rpm` and `.deb` pull in the libraries the window needs. The tarball
installs into `~/.local` (`--prefix DIR` for another place) and needs them
installed already:

```sh
# Fedora / RHEL
sudo dnf install libX11 libXi libxkbcommon libglvnd-glx libwayland-client libwayland-egl
# Debian / Ubuntu
sudo apt install libx11-6 libxi6 libxkbcommon0 libgl1 libwayland-client0 libwayland-egl1
```

`SHA256SUMS` lists the checksum of every file; `draw.debug` holds the debug
symbols that turn a crash address back into a source line.

On a Wayland session the window talks to the compositor directly; the
`.rpm` and `.deb` recommend the Wayland libraries for it. Without them draw
falls back to X11 through XWayland. On an X11 session draw uses X11, which
stays supported (see [Window backend](configuration.md#window-backend)). If a display or a library is missing,
draw says which and what to install instead of opening a window;
the check can be skipped when libraries live somewhere unusual, as on
NixOS (see [Debugging](configuration.md#debugging)).

If draw crashes, it prints a short report and appends it to
`~/.local/state/draw/crash.log` (`$XDG_STATE_HOME/draw/crash.log` when that
is set). Please attach it to the issue.

### Install on Windows

Windows x86_64 packages run on Windows 10 (1809) and later and need no
extra runtime. Both `draw.exe` and the installer are Authenticode-signed.

| Package | Install | Remove |
|---------|---------|--------|
| `draw-<version>-x86_64-pc-windows-msvc.msi` | Run the installer (per-user, no admin prompt) | **Settings → Apps** or `msiexec /x draw-*.msi` |
| `draw-<version>-x86_64-pc-windows-msvc.zip` | Extract and run `draw.exe` | Delete the extracted folder |

The MSI installs to `%LOCALAPPDATA%\Programs\draw`, adds a Start menu entry,
and registers the `.draw` file association under `HKCU\Software\Classes` so
double-clicking a `.draw` file opens it in `draw.exe`.

Package manager manifests live under `packaging/windows/`:

```powershell
# winget (using packaging/windows/winget/)
winget install UmBender.draw

# Scoop (using packaging/windows/scoop/draw.json)
scoop install packaging/windows/scoop/draw.json
```

macOS still builds from source.

### Install on NixOS

The tarball, `.deb` and `.rpm` do not run on NixOS. The repository is a
flake whose package wraps the binary with the libraries draw loads at run
time (`LD_LIBRARY_PATH`); the GL drivers come from `/run/opengl-driver`.

```sh
nix run github:UmBender/draw                # try it
nix profile install github:UmBender/draw    # install it for your user
```

In a NixOS or home-manager configuration, add the flake as an input and
install its package (or use `overlays.default` to get `pkgs.draw`):

```nix
# flake.nix
inputs.draw.url = "github:UmBender/draw";

# NixOS: environment.systemPackages; home-manager: home.packages
environment.systemPackages = [ inputs.draw.packages.${pkgs.system}.default ];
```

`nix develop` gives a shell with the Rust toolchain and the end-to-end
test tools. `scripts/nix-check.sh` builds and checks the flake in a
`nixos/nix` container with podman.

### Install on Arch Linux (AUR)

Arch Linux and Arch-based distributions can build from `packaging/aur/PKGBUILD`
or install from the AUR once published:

```sh
yay -S draw
# or
paru -S draw
```

`scripts/aur-check.sh` validates the `PKGBUILD` in an Arch Linux container
with podman.

### Install on Fedora (COPR)

Fedora users can install from a self-hosted COPR repository built from
`packaging/rpm/draw.spec`:

```sh
sudo dnf copr enable UmBender/draw
sudo dnf install draw
```

`scripts/copr-check.sh` builds and tests the RPM from a vendored offline
archive in a Fedora container with podman.

### Install via Flatpak

Install the single-file bundle from GitHub Releases:

```sh
flatpak install --user ./draw-<version>-x86_64.flatpak
```

Or add the self-hosted Flatpak repository (`scripts/flatpak-repo.sh` exports
the static OSTree repository and `draw.flatpakrepo` descriptor):

```sh
flatpak remote-add --user --if-not-exists draw https://umbender.github.io/draw/flatpak/draw.flatpakrepo
flatpak install --user draw io.github.UmBender.draw
```

### Build from source

Requirements:

- Rust **1.99** or newer (edition 2024) — install with [rustup](https://rustup.rs).
- Linux: X11, XInput and OpenGL development headers.

  ```sh
  # Fedora
  sudo dnf install libX11-devel libXi-devel mesa-libGL-devel
  # Debian / Ubuntu
  sudo apt install libx11-dev libxi-dev libgl1-mesa-dev
  ```

- Windows: MSVC toolchain (`x86_64-pc-windows-msvc`) and Windows SDK (`rc.exe` for the application icon and version resource).
- Linux: the app is developed and validated on Linux (X11 and Wayland).

```sh
git clone https://github.com/UmBender/draw.git
cd draw
cargo run --release
```

Or install the binary into `~/.cargo/bin`:

```sh
cargo install --path .
draw
```

#### System-wide with `cargo install`

To install draw for every user under `/usr/local`, build as yourself and
copy the result as root. Do not run `cargo` with `sudo`: root usually has
no Rust toolchain, and the build would leave root-owned files in
`target/` and `~/.cargo`.

```sh
# From a clone (or replace `--path .` with
# `--git https://github.com/UmBender/draw --tag v2.0.2` to skip cloning)
cargo install --path . --locked --root "$PWD/target/install"

sudo install -Dm755 target/install/bin/draw /usr/local/bin/draw
# Optional: application launcher entry and icon
sudo install -Dm644 packaging/io.github.UmBender.draw.desktop \
    /usr/local/share/applications/io.github.UmBender.draw.desktop
sudo install -Dm644 packaging/icons/draw.svg \
    /usr/local/share/icons/hicolor/scalable/apps/io.github.UmBender.draw.svg
```

Cargo warns that `target/install/bin` is not in `PATH`; that is expected,
as the binary is copied out of it. Use `--root /opt/draw` and `/opt/draw/bin/draw` (or any prefix) the same
way. To upgrade, run the same commands again. To remove it:

```sh
sudo rm -f /usr/local/bin/draw \
    /usr/local/share/applications/io.github.UmBender.draw.desktop \
    /usr/local/share/icons/hicolor/scalable/apps/io.github.UmBender.draw.svg
```

The release build is a single stripped binary of about 1 MB that opens a
window in well under 200 ms.

To build the release packages yourself, run `scripts/package.sh`: it needs
only `podman` (plus `flatpak-builder` for the Flatpak bundle) and writes
everything to `dist/`.
