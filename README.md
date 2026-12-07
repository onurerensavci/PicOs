<video src="https://github.com/user-attachments/assets/c1b5c67b-a6f1-41f1-b7b4-58b411681acd" width="100%" controls muted autoplay loop playsinline></video>

<div align="center">

<img src="assets/picos-512.png" width="168" alt="PicOs">

# PicOs

**Your DS flashcart, sorted.**<br>
Covers, save backups, a card full of the best games, review scores and launcher updates —
one small app for the SD card of a Nintendo DS flashcart running **Pico Launcher**.

<a href="https://github.com/onurerensavci/PicOs/releases/latest/download/picos-windows-x64.exe"><img src="https://img.shields.io/badge/Windows-FF5C7A?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows"></a>
&nbsp;
<a href="https://github.com/onurerensavci/PicOs/releases/latest/download/picos-macos"><img src="https://img.shields.io/badge/macOS-FF5C7A?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS"></a>
&nbsp;
<a href="https://github.com/onurerensavci/PicOs/releases/latest/download/picos-linux-x64"><img src="https://img.shields.io/badge/Linux-FF5C7A?style=for-the-badge&logo=linux&logoColor=white" alt="Download for Linux"></a>
&nbsp;
<a href="https://github.com/onurerensavci/PicOs/releases/latest"><img src="https://img.shields.io/github/v/release/onurerensavci/PicOs?style=for-the-badge&label=latest&color=1A1C24" alt="Latest release"></a>

<sub>One file, no installation · Windows, Linux and macOS · free for non-commercial use</sub>

<br><br>

<img src="docs/overview.png" width="860" alt="PicOs overview">

</div>

<br>

## What it does

<table>
<tr>
<td width="33%" valign="top">

### 🖼 Covers
Finds the games without box art and downloads it from GameTDB, already converted to Pico Launcher's format.

</td>
<td width="33%" valign="top">

### 💾 Save backups
Dated copies of every save, only when something changed. Can run by itself whenever the card goes in, and puts any backup back.

</td>
<td width="33%" valign="top">

### ★ Best games first
Fills the card from your own ROM archive by Metacritic score, keeping the games you have saves for. Preview first, then apply.

</td>
</tr>
<tr>
<td valign="top">

### 🏷 Scores & publishers
Writes the Metascore and publisher of every game for the launcher: scores on the top screen, a sort by score, a publisher filter.

</td>
<td valign="top">

### 🚀 Launcher updates
Installs and updates Pico Launcher on the card from GitHub, keeps the old one on your PC, and tells you when a new one is out.

</td>
<td valign="top">

### 🧰 Card tools
Trims the padding off game files to free space, installs a cheat database, ejects the card safely.

</td>
</tr>
</table>

PicOs never downloads games. It only organises files you already have.

## Get started

1. **Download PicOs** for your computer and start it:

   | | Download | First start |
   | --- | --- | --- |
   | **Windows** | [picos-windows-x64.exe](https://github.com/onurerensavci/PicOs/releases/latest/download/picos-windows-x64.exe) | Double-click it. Windows may say "Windows protected your PC" because the program isn't signed: click **More info**, then **Run anyway**. |
   | **macOS** (Apple silicon, M1 and later) | [picos-macos](https://github.com/onurerensavci/PicOs/releases/latest/download/picos-macos) | In Terminal, in the folder you saved it to: `chmod +x picos-macos && xattr -d com.apple.quarantine picos-macos && ./picos-macos`. The second step lets macOS open a program that isn't signed. |
   | **Linux** (x64) | [picos-linux-x64](https://github.com/onurerensavci/PicOs/releases/latest/download/picos-linux-x64) | `chmod +x picos-linux-x64 && ./picos-linux-x64`, or mark it executable in your file manager and double-click it. It uses GTK 3 for file dialogs, which desktop distributions have. |

2. **Insert your SD card.** PicOs finds it by itself (any drive with a `_pico` folder).
3. **Pick what you need** from the sidebar. When a new PicOs or a new launcher is out, a badge shows up at the top right: click it to update.

Every version is on the [releases page](https://github.com/onurerensavci/PicOs/releases). PicOs updates itself on all three systems.

<table>
<tr>
<td width="50%"><img src="docs/covers.png" alt="Covers"></td>
<td width="50%"><img src="docs/saves.png" alt="Saves"></td>
</tr>
<tr>
<td><img src="docs/selection.png" alt="Game selection"></td>
<td><img src="docs/scores.png" alt="Scores and publishers"></td>
</tr>
</table>

## The PicOs edition of Pico Launcher

PicOs installs either rasalopa's [Pico Launcher Enhanced](https://github.com/rasalopa/pico-launcher-enhanced) as released, or the
**[PicOs edition](https://github.com/onurerensavci/pico-launcher-enhanced)** (the default), which adds on the DS:

- **Metascores** on the top screen, green from 75, yellow from 50, red below, and a sort by score;
- **Menu → Publisher**: the publishers on your card, most games first; pick one to see only its games;
- **search by name**: the magnifier in the app bar opens a keyboard, with the number of games found as you type;
- a **battery light** and a **clock** in the app bar;
- **Screen & options** behind the sliders button in display settings: brightness, dimming when idle, a colour fix for yellowed top screens, the clock, the selected game's cover as the top screen's background, and the game's language;
- the **in-game exit** (hold L + Down + Start) on cards whose kernel does not tell the launcher where it is, such as the original R4, the DSTT and their clones;
- three themes of its own: Skull Night, Synth Grid and Mint Paper.

The launcher's readme has [a table of everything it adds](https://github.com/onurerensavci/pico-launcher-enhanced#what-this-edition-adds) over Pico Launcher and rasalopa's Enhanced.

Scores and publishers come from `_pico/scores.txt`, which the Scores & publishers page writes; run it again after adding or
renaming games. Installing a launcher only writes `_picoboot.nds` and its themes. Settings, play data, covers, scores, saves and
Pico Loader are left alone, and the old `_picoboot.nds` is first copied to `Documents/PicOs/LauncherBackups`.

## Command line

Every page is also a command:

| Page | Command | What it does |
|---|---|---|
| Overview | `scan` | Free space, games per folder, the same game in several versions, missing covers, save files, Pico files and themes |
| Overview | `launcher` | Installs, updates and restores Pico Launcher on the card, and sets the top screen colour fix |
| Overview | `trim` | Cuts the unused padding off the end of game files; only files that end in pure filler are touched |
| Overview | `cheats` | Installs a `usrcheat.dat` cheat database to `_pico`, where the launcher's cheat list (Y on a game) reads it |
| Covers | `covers` | Downloads missing covers from GameTDB using [PicoCover](https://scaletta.github.io/PicoCover/)'s method |
| Saves | `saves backup` / `saves restore` | Dated backups that skip unchanged saves and keep the last 30; restore backs up the card first |
| Game selection | `select` | Fills the card with the best games from your archive, by Metacritic score or your own ranked list |
| Scores & publishers | `scores` | Writes `_pico/scores.txt` with the Metascore and publisher of every game |
| Settings | `self-update` | Updates PicOs itself |

### Examples

```
picos scan
picos saves backup                      # to Documents/PicOs/SaveBackups
picos saves backup --to "C:\Users\me\OneDrive\DS Saves"
picos covers
picos select --archive "D:\My DS dumps"                 # preview, built-in Metacritic ranking
picos select --archive "D:\My DS dumps" --apply         # do it
picos select --archive "D:\My DS dumps" --rank my_list.txt
picos scores                                            # write _pico/scores.txt
picos launcher status                                   # what is on the card, what is the latest
picos launcher update                                   # install the latest PicOs edition
picos launcher update --channel official                # or rasalopa's release
picos launcher restore                                  # put the previous launcher back
picos self-update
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
- A removed game whose exact file is not in your archive is copied to `Documents/PicOs/RemovedGames` first.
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
Windows, Linux and macOS programs and attach them to it. Every PicOs then offers that version as an update.

## Credits and licence

- Cover lookup and conversion (`src/covers.rs`) come from **[PicoCover](https://github.com/Scaletta/PicoCover)**
  by Scaletta, licensed under [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/). Changes are noted
  at the top of that file.
- Cover art is downloaded from [GameTDB](https://www.gametdb.com/) at run time; none is included here.
- Pico Launcher and Pico Loader are by the [LNH team](https://github.com/LNH-team); Pico Launcher Enhanced by
  [rasalopa](https://github.com/rasalopa/pico-launcher-enhanced) (Zlib licence).
- Review scores are Metacritic Metascores; publishers come from the ROM headers.

The rest of PicOs is under the MIT licence (`LICENSE`). Because it includes PicoCover code, **PicOs as a
whole may only be used and shared for non-commercial purposes** (see `LICENSE-PicoCover`).

<br>

<div align="center">
<img src="assets/maker.png" width="88" alt="Onur Eren Savcı, pixel portrait"><br>
<sub>Made by <a href="https://github.com/onurerensavci">Onur Eren Savcı</a></sub>
</div>
