# Tautomorphism

Compact selected-text translator for CachyOS / Hyprland / Wayland.

## Build and install

Install the build and desktop dependencies on CachyOS or Arch Linux.

```bash
sudo pacman -S --needed base-devel rust git gtk4 glib2 pkgconf openssl wl-clipboard hyprland
```

For an NVIDIA GPU, install a working NVIDIA driver and the CUDA toolkit.
Keep the toolkit installed for its runtime libraries, including cuBLAS and cuRAND.
Check that `nvidia-smi` can see your GPU.

```bash
sudo pacman -S --needed cuda
TAUT_CUDA=1 ./scripts/build-release.sh
```

Running `./scripts/build-release.sh` without overrides enables CUDA when
`nvcc` is available. Use `TAUT_CUDA=1` to require it, or `TAUT_CUDA=0`
for a CPU-only build. The script optimizes for the build machine's CPU
unless you supply `RUSTFLAGS`. Plain `cargo build --release` builds for CPU.

Install both programs together. Older translator binaries can ignore the
local mode setting and send a selection to the configured remote engine.
Close any running copy before upgrading.

```bash
sudo install -m755 target/release/tautomorphism{,-config} /usr/local/bin/
```

## Hyprland

Add these bindings to your Hyprland configuration.
```ini
bind = SUPER, T, exec, tautomorphism
bind = SUPER SHIFT, T, exec, tautomorphism-config
```

## Config

The settings file is `$XDG_CONFIG_HOME/tautomorphism/config.json`, usually
`~/.config/tautomorphism/config.json`.

Open settings with the following command.
```bash
tautomorphism-config
```

Saving changed settings closes the active translation popup and releases the
cached model. The next hotkey starts the translator with the new settings.
Saving does not trigger a translation or read the clipboard.

**Reset** previews the defaults and keeps the API
credentials you have entered. Closing with unsaved changes lets you keep editing
or discard the changes. If the configuration file cannot be read or parsed,
translation stops and shows the error.

Controls appear only when applicable. Scrolling over a number or a dropdown
scrolls the page without changing its value.

### Popup settings

- Longer local translations show progress in the same popup as the result.
  The close timer starts when the translation appears. Click **×** during
  translation to cancel. The small **API**, **GPU**, or **CPU** label shows
  the source. Hover over it for details. Only the translation is copied.
- Any enabled close rule can dismiss the popup. Uncheck **Auto-close after**
  to turn off the timer. The distance rule measures movement from the position
  where the popup opened, even if the pointer never entered the popup.
- **Near pointer** uses the pointer position when the popup first appears
  and the offsets in **Advanced settings**. If the result needs more room,
  the popup can switch sides to fit on the same monitor. **Center** keeps
  the popup centered as its size changes. **Let Hyprland decide** lets you
  control floating separately.
- Keeping focus in the original app disables closing on focus loss. Enable a
  pointer rule or a timer in this mode because Esc needs keyboard focus.
- Closing on any pointer movement inside the popup disables text selection.
- Restoring the clipboard puts the previous text back after reading the
  selection. Copying the translation replaces it only when translation succeeds.

## Translation modes

Select **Mode** in the **Translation** section. Both modes have searchable
**Translate from** and **Translate to** lists. Only the source supports
**Detect language**. Local AI remembers its own language pair.

### Local AI

Choose **Local AI**, a model, and a target language. Click **Save**.
The Rust application runs Hy-MT2 directly through Candle. No separate model
server, Python environment, or API key is required. A local translation
failure never sends the selection to a remote translation service.

| Hy-MT2 model | Download | Use |
| --- | ---: | --- |
| 1.8B Q4_K_M | 1.13 GB | Smallest download |
| 1.8B Q6_K | 1.47 GB | Default |
| 7B Q4_K_M | 4.62 GB | Larger model for more demanding text |

- **GPU first (CUDA), then CPU** is the default on CUDA builds. Select
  **CPU only** to keep inference off the GPU. The popup shows the device
  actually used. CPU-only builds hide the device selector.
- Saving checks the model directory beside the config file, usually
  `~/.config/tautomorphism/models/`, and the Hugging Face cache
  (`HF_HUB_CACHE`, `HF_HOME/hub`, or the default cache). A matching verified
  file is reused in place. Missing files download to the model directory from
  Tencent's [1.8B](https://huggingface.co/tencent/Hy-MT2-1.8B-GGUF) or
  [7B](https://huggingface.co/tencent/Hy-MT2-7B-GGUF) repository.
- Downloads use a pinned revision and SHA-256 verification. **Cancel** leaves
  a partial download and keeps local mode selected. Save again or translate
  to resume. A new translation also checks for a missing model on cold start.
- Translation works offline once the file is available. With a desktop D-Bus
  session, the translator reuses the loaded model for five minutes after
  the popup closes. Very long selections are split into smaller segments.

### Remote API

Existing configurations and new installations default to **Remote API**.

- Google Free is the default and needs no key.
- Google Cloud requires an API key.
- Baidu requires an app ID and secret.

The editor remembers separate targets for Google and Baidu and converts
shared source languages to the selected engine's codes. If the source is
unavailable in the new list, the editor selects automatic detection there.
The Google lists use [Google's NMT language codes](https://docs.cloud.google.com/translate/docs/languages).
The Baidu lists cover the [common languages](https://baidufanyi.apifox.cn/doc-1006685).
An existing code outside these lists appears as **Saved language**.

## Other

If Hyprland still focuses the popup, add these rules.
```ini
windowrule = match:class ^(dev.orderization.Tautomorphism)$, no_initial_focus on
windowrule = match:class ^(dev.orderization.Tautomorphism)$, no_focus on
```
