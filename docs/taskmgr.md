<div align="center">

<img src="../data/icons/io.github.hafij_deu.Harbor.TaskManager.svg" width="88" alt="Harbor Task Manager icon">

# Harbor Task Manager

**A Windows 11-style Task Manager for GNOME.**

[![Release](https://img.shields.io/github/v/release/Hafij-DEU/harbor?filter=taskmgr-v*&label=release&color=1e88e5)](https://github.com/Hafij-DEU/harbor/releases?q=taskmgr-v&expanded=true)
![Rust](https://img.shields.io/badge/GTK%204-Rust-3776ab?logo=rust&logoColor=white)

[← Harbor](../README.md) · [Files](files.md) · [Settings](../settings/README.md) · [Android](../android/README.md)

</div>

---

## Build and run

Use stable Rust with Cargo, a C linker, binutils, pkg-config and development files for GTK 4.14+ and libadwaita 1.7+. On Debian or Ubuntu with GLib development files, the build wrapper can also link installed GTK and libadwaita runtime libraries. From the repository root run

```sh
bash taskmgr/cargo.sh test --release --locked --manifest-path taskmgr/Cargo.toml
./build-deb.sh taskmgr
bin/harbor-taskmgr --page performance:memory
bin/harbor-taskmgr sweep-report --json
```

Version 0.4.1 runs entirely in Rust. The native GTK 4 and libadwaita frontend uses Cairo for its live graphs. A background thread reads Linux process and device counters. Two separate Rust helpers handle privileged process actions and memory tuning through polkit. Settings remain in `$XDG_CONFIG_HOME/harbor/taskmgr.json` and cumulative history in `$XDG_DATA_HOME/harbor/app-history.json`, with the usual ~/.config and ~/.local/share defaults. Settings → What’s new reads the bundled [release data](../taskmgr/releases.json). Add each release first and keep the version in sync with Cargo.toml.

For testing, use private XDG config and data directories and set `HARBOR_DRY_RUN=1` to suppress app actions. Preferences still save. Resizing swap stages a replacement before switching, so the new file plus 2 GiB of free space must fit alongside the old one. The screenshots below show the restored layout. Light and dark modes follow the desktop. The Rust frontend approximates Harbor glass presets.

![Processes](taskmgr-processes.png)

## Pages

| Page | What it does |
| --- | --- |
| **Processes** | Apps, Background processes and System processes with live CPU, memory, disk and network columns. End task, Efficiency mode, Run new task and Properties. |
| [**Performance**](#performance) | 60-second graphs for CPU (overall or per core), Memory (with compressed zram memory), Swap, every disk, every network adapter and the GPU. |
| [**Memory Sweep**](#memory-sweep) | What fills your RAM, suggestions to free it, and the files held in `/tmp` and `/dev/shm`. |
| **App history** | Resource use per app over time. |
| **Startup apps** | Add installed apps to start when you sign in, or enable and disable existing entries. |
| **Users** | Resource use per signed-in user. |
| **Details** | Every process; End process tree and Set priority. |
| **Services** | Start, stop and restart system services. |
| [**Settings**](#settings) | Update speed, start page, high-memory warning and memory optimisation. |

Linux has no per-process network speed without root. The Network column shows open connections per process; the total at the top is real.

## Performance

| CPU | Memory |
| --- | --- |
| ![CPU](taskmgr-performance-cpu.png) | ![Memory](taskmgr-performance-memory.png) |
| **Per-core CPU** | **Disk** |
| ![Cores](taskmgr-performance-cores.png) | ![Disk](taskmgr-performance-disk.png) |
| **Network** | **GPU** |
| ![Network](taskmgr-performance-network.png) | ![GPU](taskmgr-performance-gpu-light.png) |

## Memory Sweep

![Memory Sweep](taskmgr-sweep.png)

## Settings

Memory optimisation sets zram size and compression, the swap file, zswap, swappiness and cache pressure. Changes that need root ask for your password through polkit.

**Glass** offers Harbor, Off, Soft, Strong and Planner styles. Custom preserves your existing glass configuration.

![Settings](taskmgr-settings.png)

## Gallery

<table>
<tr>
<td width="33%"><img src="taskmgr-processes-light.png" alt=""><br><sub>Processes, light</sub></td>
<td width="33%"><img src="taskmgr-history.png" alt=""><br><sub>App history</sub></td>
<td width="33%"><img src="taskmgr-startup.png" alt=""><br><sub>Startup apps</sub></td>
</tr>
<tr>
<td><img src="taskmgr-users.png" alt=""><br><sub>Users</sub></td>
<td><img src="taskmgr-details.png" alt=""><br><sub>Details</sub></td>
<td><img src="taskmgr-services.png" alt=""><br><sub>Services</sub></td>
</tr>
<tr>
<td><img src="taskmgr-performance-memory-details.png" alt=""><br><sub>Memory details</sub></td>
<td><img src="taskmgr-performance-memory-light.png" alt=""><br><sub>Memory, light</sub></td>
<td><img src="taskmgr-performance-swap.png" alt=""><br><sub>Swap</sub></td>
</tr>
<tr>
<td><img src="taskmgr-sweep-light.png" alt=""><br><sub>Memory Sweep, light</sub></td>
<td><img src="taskmgr-settings-light.png" alt=""><br><sub>Settings, light</sub></td>
<td></td>
</tr>
</table>

## Install

```bash
sudo apt install ./harbor-taskmgr_*_$(dpkg --print-architecture).deb
harbor-taskmgr                          # or: harbor-taskmgr --page performance:memory
```

Get the `.deb` from [Releases](https://github.com/Hafij-DEU/harbor/releases?q=taskmgr-v&expanded=true).

---

<div align="center"><sub><a href="../README.md">Harbor</a> · <a href="files.md">Files</a> · <a href="../settings/README.md">Settings</a> · <a href="../android/README.md">Android</a></sub></div>
