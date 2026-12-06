1. To install this program, make sure you have Rust and Cargo installed. Then, run the following command within this project's root directory:

```bash
cargo install --path .
```

2. A config file will be generated in `~/.config/imagepicker/imagepicker.conf` the first time the program runs. You may also generate a config file with:

```bash
imagepicker --mkconfig
```

NOTE: This program can theoretically work on any desktop environment or window manager, and any wallpaper daemon. It should also work on both X11 and Wayland.
