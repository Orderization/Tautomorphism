# Tautomorphism

Translate selected text on Hyprland with a remote API or offline with Hy-MT2.

## Build and install

On CachyOS or Arch Linux, the build script enables CUDA automatically if it finds `nvcc`.

```bash
sudo pacman -S --needed base-devel rust git gtk4 glib2 pkgconf openssl wl-clipboard hyprland
# For NVIDIA GPU support, install the driver and uncomment the next line.
# sudo pacman -S --needed cuda
./scripts/build-release.sh
sudo install -m755 target/release/tautomorphism{,-config} /usr/local/bin/
```

Before upgrading, close the old translator. Older versions may send selections
to a remote API even when you select Local AI.

## Config

Run `tautomorphism-config` to open settings.

## Hyprland

Add your preferred keybindings for `tautomorphism` and `tautomorphism-config` to your Hyprland configuration.

```ini
bind = SUPER, T, exec, tautomorphism
bind = SUPER SHIFT, T, exec, tautomorphism-config
```

If the popup takes focus, add these rules.

```ini
windowrule = match:class ^(dev.orderization.Tautomorphism)$, no_initial_focus on
windowrule = match:class ^(dev.orderization.Tautomorphism)$, no_focus on
```
