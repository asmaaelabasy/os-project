# LPM

A Linux process manager for the terminal. It lists every process, refreshes every 2 seconds, and can end, pause or re-prioritise processes. Before it ends anything, it checks what the process would affect.

## Install

```sh
cargo build --release
sudo install -m 755 target/release/lpm /usr/local/bin/lpm
install -m 644 lpm.desktop lpm-admin.desktop ~/.local/share/applications/
```

The two launchers run `/usr/local/bin/lpm`, so install the program there first. Full steps, including how to update and uninstall: [docs/release.md](docs/release.md).

## Run

| Command | What it does |
|---|---|
| `lpm` | Shows a start screen: run as administrator or as a normal user |
| `lpm --user` | Normal user: you can act only on your own processes |
| `lpm --admin` | Administrator: asks for your password once, then can act on any process |
| `lpm --once` | Prints one table and exits |
| `lpm --help` | Lists these options (`-h`) |
| `lpm --version` | Shows the version (`-V`) |

An unknown option, or `--admin` together with `--user`, is refused with exit code 2.

The choice holds for the whole session. To switch, quit and start LPM again.
