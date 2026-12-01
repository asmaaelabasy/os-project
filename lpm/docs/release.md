# Releasing and installing LPM

## Build

From `lpm/`:

```sh
cargo test             # all tests must pass
cargo build --release  # creates target/release/lpm
```

## Package for other people

```sh
packaging/build-release.sh   # runs the tests, builds, creates target/release-pkg/lpm-<version>-linux-<arch>.tar.gz
```

Give people only the `.tar.gz`. It holds the compiled program (symbol names stripped), the two
launchers, `install.sh` and `uninstall.sh`. No source code. They run:

```sh
tar xzf lpm-0.1.0-linux-x86_64.tar.gz
cd lpm
sudo ./install.sh     # program → /usr/local/bin/lpm, launchers → /usr/local/share/applications/
sudo ./uninstall.sh   # removes exactly those three files
```

The binary is built against this machine's glibc, so the target machine needs a similar or newer
Linux (check with `ldd --version`). Bump `version` in `Cargo.toml` before each new release.

The rest of this file is the manual install from source.

## Install the program

```sh
sudo install -m 755 target/release/lpm /usr/local/bin/lpm
```

The launchers and the administrator relaunch both depend on this path:
- `lpm.desktop` and `lpm-admin.desktop` run `/usr/local/bin/lpm` by its absolute path.
- In administrator mode, LPM restarts itself through `sudo` using its own program file. A copy in `/usr/local/bin` (owned by root, not writable by users) is safer to run as root than a copy in your home folder.

Check: `/usr/local/bin/lpm --once | head -3` prints the table header and the first processes.

## Install the launchers

For your user only:

```sh
install -m 644 lpm.desktop lpm-admin.desktop ~/.local/share/applications/
```

For every user on the machine:

```sh
sudo install -m 644 lpm.desktop lpm-admin.desktop /usr/share/applications/
```

Both launchers have `Terminal=true`: the desktop opens a terminal window and starts LPM in it.

| Launcher | Runs | Result |
|---|---|---|
| LPM | `/usr/local/bin/lpm --user` | Normal user, no password |
| LPM (Administrator) | `/usr/local/bin/lpm --admin` | Asks for your password, then runs as root |

If the password is refused, LPM continues as a normal user and says so in the status line.

## Update

Build again and repeat "Install the program". The launchers don't need to change.

## Uninstall

```sh
sudo rm /usr/local/bin/lpm
rm -f ~/.local/share/applications/lpm.desktop ~/.local/share/applications/lpm-admin.desktop
sudo rm -f /usr/share/applications/lpm.desktop /usr/share/applications/lpm-admin.desktop
```
