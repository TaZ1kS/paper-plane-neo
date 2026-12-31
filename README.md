# Paper Plane Neo

Modern, mobile- and touchscreen-first Telegram client for Linux phones (**Droidian / Phosh**) and desktops — built on **GTK4**, **libadwaita 1.6+**, **Rust**, and **TDLib 1.8.61**.

Forked from [`paper-plane-developers/paper-plane`](https://github.com/paper-plane-developers/paper-plane) with upstream GNOME 47 updates, **stock GTK4** compatibility (no custom `gtk-reversed-list.patch` needed), fast x86_64 compilation (`clang + lld`), and native ARM64 `.deb` packaging.

## What's New in Paper Plane Neo

### Mobile & Touchscreen Optimization
- Narrow phone-friendly layout (`300px` min width, `600sp` mobile split-view breakpoint, `X-Purism-FormFactor=Workstation;Mobile;`).
- **Swipe-to-reply** (`GtkGestureDrag` with horizontal axis lock and visual feedback).
- **Long-press context menu** with haptic feedback via `feedbackd` (`org.sigxcpu.Feedback`, zero overhead on desktop).
- **Double-tap quick reaction** (`❤️`).
- Touch-sized `44px` controls on header bars, action bar, and scroll-to-bottom button.
- Viewport resize anchoring so the chat stays pinned to the bottom when the on-screen keyboard opens/closes.

### Modern Telegram Features (TDLib 1.8.61)
- **Stock GTK4 chronological chat history** (no patched GTK4 required).
- **Message reactions** (reaction pills below bubbles, click/tap to toggle, quick-reaction menu).
- **Voice notes & audio player** (inline download + progress bar + `GtkMediaFile` playback).
- **Animated GIFs** (auto-download looping muted playback).
- **Round video notes** (circular clipped playback + duration badge).
- **Interactive polls** (vote directly inside the bubble with percentage bars).
- **Copy text & forward message** dialog.
- **Open & Save As…** for any downloaded file (`GtkFileLauncher` + `GtkFileDialog`).
- **In-chat message search** (`GtkSearchBar`) & **pinned message banner**.
- Graceful previews for modern message types (stories, calls, contacts, paid media, checklists, giveaways, dice, invoices).
- Runtime API credentials via CLI (`--client-id` / `--client-secret`) or env (`PAPER_PLANE_NEO_API_ID` / `PAPER_PLANE_NEO_API_HASH`).

## Fast Local Build on x86_64

Uses `clang` + `lld`, thin LTO for release, `opt-level = 2` for deps in dev mode, and prebuilt TDLib 1.8.61 (zero C++ TDLib compile time):

```bash
./scripts/build-x86.sh debug    # fast incremental dev build
./scripts/build-x86.sh release  # optimized release build
```

Works natively if GTK4/libadwaita/libshumate/librlottie/TDLib dev packages + Rust stable are installed on the host, or automatically falls back to a reusable native `amd64` `debian:trixie` Docker image.

## Droidian ARM64 `.deb`

Native ARM64 `.deb` packages are built automatically via GitHub Actions (`.github/workflows/droidian-arm64.yml`) using `ubuntu-24.04-arm` + prebuilt `tdlib-1.8.61-linux-aarch64.zip` (no slow C++ TDLib build or QEMU emulation).

Install on Droidian:
```bash
sudo apt install ./paper-plane-neo_*_arm64.deb
paper-plane-neo-droidian
```

## License

GPL-3.0+ (same as upstream Paper Plane).
