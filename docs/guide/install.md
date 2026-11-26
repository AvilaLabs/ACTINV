# Install ACTINV

Choose the desktop for a graphical workflow, or install the CLI and Python package for scripts and notebooks. Nuclear data are installed separately.

## Desktop

Open the [ACTINV download page](https://actinv.avilalabs.org/download/) and choose the package for your computer. No Rust or Python installation is required.

| Computer | Package | First launch |
| --- | --- | --- |
| Windows, Intel or AMD 64-bit | Installer or portable ZIP | Install and open ACTINV from Start; for the ZIP, extract it and open `ACTINV.exe` |
| Mac, Apple Silicon | Apple Silicon disk image | Open the DMG and drag ACTINV to Applications |
| Mac, Intel | Intel disk image | Open the DMG and drag ACTINV to Applications |
| Linux, Intel or AMD 64-bit | AppImage | Allow execution in file properties, then double-click |

The **0.6.0-preview.1** desktop is unsigned and uses solver **1.7.0**; the CLI and Python packages are at 1.7.2, whose changes reach the desktop in its next preview. It organises setup as numbered steps and adds an Export page that saves a report page, charts and tables; see [What's new in 1.7](whats-new-1.7.md). Its Outputs page has controls for gas production and every uncertainty channel, including the `flux` channel, and the gamma projectile is on Overview & data. Download filenames identify the desktop version and architecture.

For platform launch notices and the optional Linux application-menu shortcut, see the [desktop installation details](https://github.com/AvilaLabs/ACTINV/blob/master/docs/DESKTOP_INSTALL.md). Use the [desktop walkthrough](desktop.md) for calculation setup.

## CLI and Python

On Python 3.9 or newer, install ACTINV into a virtual environment. This gives you both `import actinv` and the `actinv` terminal command.

Linux and macOS:

```bash
python3 -m venv actinv-env
source actinv-env/bin/activate
python -m pip install actinv
actinv --version
```

Windows (PowerShell or Command Prompt):

```powershell
py -m venv actinv-env
actinv-env\Scripts\python -m pip install actinv
actinv-env\Scripts\actinv --version
```

A virtual environment avoids two common failures. Recent Linux distributions and Homebrew Python refuse `pip install` outside one ("externally-managed-environment"). On Windows, a plain install can leave the `actinv` command off your PATH. In a new terminal, run `source actinv-env/bin/activate` again, or on Windows call `actinv-env\Scripts\actinv`. If you only want the terminal command, `pipx install actinv` puts it on your PATH in one step. In a conda environment, `python -m pip install actinv` works as written.

Supported platforms have prebuilt wheels. If a matching wheel is unavailable, pip may attempt a source build; use a [standalone executable](https://github.com/AvilaLabs/ACTINV/releases/tag/v1.7.2) if you want to avoid setting up a compiler.

For a reproducible installation of this handbook's software version, run this inside the environment:

```bash
python -m pip install actinv==1.7.2
```

If you already use Rust, install just the CLI from crates.io:

```bash
cargo install --locked actinv-cli --version 1.7.2
```

The Python package and `cargo install actinv-cli` install the terminal interface. Get the desktop from the download page.

## Install the nuclear data

Choose a working folder for your problems and run:

```bash
actinv data fetch
actinv data verify
```

The default neutron bundle downloads about 186 MiB and installs about 276 MiB in `actinv-data/v1.3.0/` inside that folder. The first calculation creates a separate prepared-data cache. [Data setup](data.md) explains custom locations, other particles, covariance bundles, and offline installation.

### If `fetch` stops with `http status: 403`

The two decay files (`endfb-viii-0-decay` and `jeff-3-3-decay`) come from the IAEA Nuclear Data Section, whose site
now refuses automated downloads. ACTINV keeps byte-identical copies in the
[decay-sources-v1 release](https://github.com/AvilaLabs/ACTINV/releases/tag/decay-sources-v1). From 1.7.2, `fetch`
takes them from there by itself when the IAEA refuses. With 1.7.1 or earlier, install them once in the same working
folder, then run `fetch` again; it checks them against the catalog and downloads the rest:

```bash
mkdir -p actinv-data/v1.3.0/decay && cd actinv-data/v1.3.0/decay
for f in endf-b-viii-0_decay jeff-3-3_decay; do
  curl -fLO "https://github.com/AvilaLabs/ACTINV/releases/download/decay-sources-v1/$f.sublib.zip"
  unzip -o "$f.sublib.zip" "$f.dat" && rm "$f.sublib.zip"
done
cd ../../.. && actinv data fetch
```

On Windows, download the two `.sublib.zip` files from the release page and extract the `.dat` file inside each into
`actinv-data\v1.3.0\decay\`. An existing `actinv-data` folder from an earlier version already has these files, and
`fetch` reuses them.

Continue with [Your first calculation](quick-start.md).
