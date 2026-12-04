# PicoTools

A small, free toolbox for the SD card of a Nintendo DS flashcart running **Pico Launcher** / Pico Loader
(DSpico, R4 and other supported carts). One program, no installation:

| Command | What it does |
|---|---|
| `scan` | Free space, games per folder, the same game in several versions, missing covers, save files, Pico files and themes |
| `saves backup` | Copies every save file into a dated folder, skips it when nothing changed, keeps the last 30 |
| `covers` | Downloads missing covers from GameTDB and converts them to Pico Launcher's format (`_pico/covers/nds/<CODE>.bmp`) |
| `select` | Fills the card with the best games from your own ROM archive, following a ranked list. Preview first, `--apply` to do it |

Double-click `picotools.exe` to open the window, or use the commands below from a terminal.

![Overview](docs/overview.png)

| Covers | Game selection |
|---|---|
| ![Covers](docs/covers.png) | ![Selection](docs/selection.png) |

PicoTools never downloads games. It only organises files you already have.

## Usage

```
picotools scan
picotools saves backup                      # to Documents/PicoTools/SaveBackups
picotools saves backup --to "C:\Users\me\OneDrive\DS Saves"
picotools covers
picotools select --archive "D:\My DS dumps" --rank my_list.txt            # preview
picotools select --archive "D:\My DS dumps" --rank my_list.txt --apply    # do it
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

The ranked list is plain text (codes separated by spaces, `#` comments) or a CSV with a `code` column
and an optional `keep` column. See [`examples/rank_example.txt`](examples/rank_example.txt).

## Building

```
cargo build --release
```

Release builds for Windows, Linux and macOS are made by GitHub Actions when a `v*` tag is pushed.

## Credits and licence

- Cover lookup and conversion (`src/covers.rs`) come from **[PicoCover](https://github.com/Scaletta/PicoCover)**
  by Scaletta, licensed under [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/). Changes are noted
  at the top of that file.
- Cover art is downloaded from [GameTDB](https://www.gametdb.com/) at run time; none is included here.
- Pico Launcher and Pico Loader are by the [LNH team](https://github.com/LNH-team).

The rest of PicoTools is under the MIT licence (`LICENSE`). Because it includes PicoCover code, **PicoTools as a
whole may only be used and shared for non-commercial purposes** (see `LICENSE-PicoCover`).
