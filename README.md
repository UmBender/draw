# draw

[![CI](https://github.com/UmBender/draw/actions/workflows/ci.yml/badge.svg)](https://github.com/UmBender/draw/actions/workflows/ci.yml)

A minimal, fast, keyboard-first scratch canvas for competitive programming.

Sketch a graph, a DP table or a geometry case while you think, then throw it
away. Nothing needs configuring and every tool has a shortcut. If it crashes,
`draw --recover` brings your drawing back.

<!-- screenshot: added by the owner -->

## Install

Download the Linux x86_64 tarball from
[GitHub Releases](https://github.com/UmBender/draw/releases), then:

```sh
tar xzf draw-*.tar.gz && draw-*/install.sh
```

It installs into `~/.local`. The [Install page](https://umbender.github.io/draw/install.html)
lists the libraries it needs and the other ways to install (`.rpm`, `.deb`,
Flatpak, NixOS, AUR, COPR, from source).

## Documentation

- [Documentation site](https://umbender.github.io/draw/): features, keyboard
  reference, formulas and configuration.
- [Contributing](https://umbender.github.io/draw/contributing.html): how to
  build, test and send changes.

### Debugging

| Flag | Values | Effect |
|------|--------|--------|
| `--backend` | `wayland` (default on Wayland sessions), `x11` | Window backend on Linux; `x11` stays supported |

The other troubleshooting flags are in
[Configuration](https://umbender.github.io/draw/configuration.html#debugging).

## License

[MIT](LICENSE) © 2026 Gustavo Bender
