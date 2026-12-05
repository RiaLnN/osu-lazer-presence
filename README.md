# osu_activity

`osu_activity` shows your osu!lazer activity in Discord Rich Presence on Linux with Hyprland. It reads the osu!lazer window title to show the main menu or the current beatmap and difficulty. It clears the activity when the osu!lazer window closes.

## Requirements

- Linux with a running Hyprland session.
- osu!lazer with the window class `sh.ppy.osu`.
- The Discord desktop client running and reachable through its local IPC socket.
- A current stable Rust toolchain with Cargo and a C toolchain for building native dependencies.

## Build and run

From the repository directory, run the following in a terminal inside your Hyprland session.

```sh
cargo build --locked --release
./target/release/osu_activity
```

Leave the process running while you play. Press `Ctrl+C` to stop it. If startup fails, check that `XDG_RUNTIME_DIR` and `HYPRLAND_INSTANCE_SIGNATURE` are set in your terminal. If the presence does not appear, check Discord's activity sharing setting and confirm that `hyprctl clients` lists osu!lazer with the expected window class.

## Beatmap lookup

When a beatmap first appears, the utility sends the artist and song title from the window title to the Catboy beatmap search API (`catboy.best`). If the lookup succeeds, the Discord activity can include cover art, star rating, BPM, difficulty stats, and a timer based on the beatmap duration. The title and difficulty can still be displayed if metadata is unavailable.
