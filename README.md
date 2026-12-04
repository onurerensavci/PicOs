<img src="assets/picotools-256.png" width="96" align="right" alt="PicoTools icon">

# PicoTools

A small, free toolbox for the SD card of a Nintendo DS flashcart running **Pico Launcher** / Pico Loader
(DSpico, R4 and other supported carts). One program, no installation.

## Download

**Windows: [PicoTools for Windows (.exe)](https://github.com/onurerensavci/PicoTools/releases/latest/download/picotools-windows-x64.exe)**:
one file, no installation. Save it anywhere (your Desktop is fine) and double-click it. PicoTools tells you when a new
version is out and updates itself with one click.

Windows may show "Windows protected your PC" the first time, because the program isn't signed: click **More info**, then
**Run anyway**. Linux builds are on the [releases page](https://github.com/onurerensavci/PicoTools/releases/latest).

| Page / command | What it does |
|---|---|
| Overview · `scan` | Free space, games per folder, the same game in several versions, missing covers, save files, Pico files and themes |
| Covers · `covers` | Downloads missing covers from GameTDB and converts them to Pico Launcher's format, using [PicoCover](https://scaletta.github.io/PicoCover/)'s method |
| Saves · `saves backup` | Copies every save file into a dated folder, skips it when nothing changed, keeps the last 30. Optionally does it by itself whenever the card is inserted |
| Saves · `saves restore` | Puts a backup's saves back on the card, after backing up the ones that are there |
| Overview · `trim` | Cuts the unused padding off the end of the game files to free space; only files that end in pure filler are touched |
| Overview · `cheats` | Installs a `usrcheat.dat` cheat database to `_pico`, where the launcher's cheat list (Y on a game) reads it |
| Game selection · `select` | Fills the card with the best games from your own ROM archive, by Metacritic score (built in) or your own ranked list. Preview first, then apply |
| Scores & publishers · `scores` | Writes `_pico/scores.txt`: the Metascore and publisher of every game on the card, for the launcher below |
| Launcher · `launcher` | Installs and updates Pico Launcher on the card from GitHub releases, keeps a copy of the old one on your PC, and puts it back if you ask. Also sets the top screen colour fix for yellowed screens |
| Settings · `self-update` | Updates PicoTools itself |

![Overview](docs/overview.png)

| Launcher | Scores & publishers |
|---|---|
| ![Launcher](docs/launcher.png) | ![Scores](docs/scores.png) |

| Covers | Game selection |
|---|---|
| ![Covers](docs/covers.png) | ![Selection](docs/selection.png) |

PicoTools never downloads games. It only organises files you already have.

## The PicoTools edition of the launcher

The Launcher page can install either rasalopa's [Pico Launcher Enhanced](https://github.com/rasalopa/pico-launcher-enhanced)
as released, or the **[PicoTools edition](https://github.com/onurerensavci/pico-launcher-enhanced)** (the default), which adds:

- the Metascore of the highlighted game on the top screen, green from 75, yellow from 50, red below;
- a sort by score in display settings;
- **Menu → Publisher**: a list of the publishers on your card, most games first; pick one to see only its games.
- a battery light and a clock in the app bar;
- **Display settings → sliders button**: brightness, dimming when idle, the top screen colour fix, the clock, the selected game's cover as the top screen's background, and the game's language;
- the in-game exit on cards whose kernel does not tell the launcher where it is (original R4, DSTT and clones);
- three themes: Skull Night, Synth Grid and Mint Paper.

Both read `_pico/scores.txt`, which the Scores & publishers page writes. Run it again after adding or renaming games.

Installing a launcher only writes `_picoboot.nds` and the themes that come with it. Settings, play data, covers,
scores, saves and Pico Loader are left alone, and the old `_picoboot.nds` is first copied to
`Documents/PicoTools/LauncherBackups`.

## Usage

```
picotools scan
picotools saves backup                      # to Documents/PicoTools/SaveBackups
picotools saves backup --to "C:\Users\me\OneDrive\DS Saves"
picotools covers
picotools select --archive "D:\My DS dumps"                 # preview, built-in Metacritic ranking
picotools select --archive "D:\My DS dumps" --apply         # do it
picotools select --archive "D:\My DS dumps" --rank my_list.txt
picotools scores                                            # write _pico/scores.txt
picotools launcher status                                   # what is on the card, what is the latest
picotools launcher update                                   # install the latest PicoTools edition
picotools launcher update --channel official                # or rasalopa's release
picotools launcher restore                                  # put the previous launcher back
picotools self-update
```

The card is found automatically (any drive with a `_pico` folder); use `--sd F:\` to choose one.

### How `select` decides

- A game is identified by the first 3 characters of its header game code, so regional versions and
  renamed copies of the same game count once (USA, then Europe, then other regions; Japanese last).
- Games already on the card are never copied again.
- Games with a save file next to them are always kept (`--allow-removing-saved` turns this off).
  `--keep IPK,AZE` forces more games.
- The budget is: free space + games in the target folder - a safety margin (200 MB by default).
- Only `.nds` files directly inside the target folder (`ROMs/DS` or `Games` by default) are removed.
  Save files, other folders, `_pico` and system files are never touched.
- A removed game whose exact file is not in your archive is copied to `Documents/PicoTools/RemovedGames` first.
- Copies are written as `.part` and renamed after their size is verified.

Without `--rank`, games are ranked by Metascore ([`data/metacritic.tsv`](data/metacritic.tsv), about 380 DS games;
licensed tie-ins and older editions of yearly sports games are left out, the newest edition stays). Your own ranked list
is plain text (codes separated by spaces, `#` comments) or a CSV with a `code` column and an optional `keep` column.
See [`examples/rank_example.txt`](examples/rank_example.txt).

### Publishers

The publisher comes from the maker code in each ROM's header, named with [`data/makers.tsv`](data/makers.tsv). It is the
publisher of that release, so a European release published by Nintendo shows as Nintendo. Unknown codes are left out;
additions to the table are welcome.

## Building

```
cargo build --release
```

Publishing a release on GitHub (tag `vX.Y.Z`, matching `version` in `Cargo.toml`) makes GitHub Actions build
Windows, Linux and macOS programs and attach them to it. Every PicoTools then offers that version as an update.

## Credits and licence

- Cover lookup and conversion (`src/covers.rs`) come from **[PicoCover](https://github.com/Scaletta/PicoCover)**
  by Scaletta, licensed under [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/). Changes are noted
  at the top of that file.
- Cover art is downloaded from [GameTDB](https://www.gametdb.com/) at run time; none is included here.
- Pico Launcher and Pico Loader are by the [LNH team](https://github.com/LNH-team); Pico Launcher Enhanced by
  [rasalopa](https://github.com/rasalopa/pico-launcher-enhanced) (Zlib licence).
- Review scores are Metacritic Metascores; publishers come from the ROM headers.

The rest of PicoTools is under the MIT licence (`LICENSE`). Because it includes PicoCover code, **PicoTools as a
whole may only be used and shared for non-commercial purposes** (see `LICENSE-PicoCover`).
