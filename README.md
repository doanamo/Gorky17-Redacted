<p align="center">
  <img src="https://raw.githubusercontent.com/doanamo/Gorky17-Redacted/site/assets/logo/title.png" alt="Gorky 17" width="480">
</p>

<h3 align="center">GORKY 17 Redacted</h3>

<p align="center">
  <a href="https://github.com/doanamo/Gorky17-Redacted/actions"><img src="https://img.shields.io/badge/build-wip-lightgrey" alt="Build"></a>
  <a href="https://github.com/doanamo/Gorky17-Redacted/releases"><img src="https://img.shields.io/badge/version-0.1-blue" alt="Version"></a>
  <a href="#legal-and-license"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License"></a>
</p>

<p align="center">
  <a href="https://doanamo.github.io/Gorky17-Redacted/"><b>Website</b></a> ·
  <a href="https://github.com/doanamo/Gorky17-Redacted/releases">Releases</a> ·
  <a href="https://github.com/doanamo/Gorky17-Redacted/issues">Issues</a>
</p>

## About

Welcome to **Gorky 17 Redacted** - an unofficial native recompilation project to revive and modernize an old Polish game from 1999 called [Gorky 17](https://en.wikipedia.org/wiki/Gorky_17) (also known as *Odium*) by *Metropolis Software* studio.

For screenshots, features and how to download/install and play this port, see the [website](https://doanamo.github.io/Gorky17-Redacted/). This project aims to deliver on the following high-level technical goals:
- Native support on modern architectures (currently macOS, but other platforms to follow soon).
- Support for high resolution and widescreen displays.
- Modern and improved graphics rendering.
- High performance and low battery usage.
- Bug fixes for common and game breaking issues.
- Every feature can be toggled and customized.
- Optional difficulty and balance changes.
- Many quality of life changes.

In order to play the game with the features provided by this project, you will need to obtain a legally purchased copy. You can acquire one digitally from either [GOG](https://www.gog.com/game/gorky_17) or [Steam](https://store.steampowered.com/app/253920/Gorky_17), and while other or earlier/original releases might work - they were not tested yet.

Read about project's [AI use disclosure](#ai-use-disclosure) below.

## Building from source

Players interested in only playing the game should download latest [binary release](https://github.com/doanamo/Gorky17-Redacted/releases) suitable for their platform.

### Requirements

- [Rust](https://rustup.rs/) 1.85 or newer
- An original copy of Gorky 17

### Optional

- [innoextract](https://constexpr.org/innoextract/) -  Lets the launcher extract the game from GOG installer on non-Windows platforms. Not necessary if you have game files in already installed format.
- [Ghidra](https://ghidra-sre.org/), [OpenJDK 25](https://openjdk.org/) and Python 3 -  Only needed to regenerate the reverse engineering analysis of the game's original executable that is used for native recompilation.

### Compilation

Execute `RunLauncher.sh` which invokes a build script that will incrementally recompile both. `RunGame.sh` behaves similarly, but will work only after initial setup in the launcher has been completed. [FFmpeg](https://ffmpeg.org/) is downloaded once and compiled automatically on the first build.

## Reporting problems

Feel free to report any problem you encounter on the [issue tracker](https://github.com/doanamo/Gorky17-Redacted/issues). You may provide as much information as you can to make reproducing and fixing an issue easier for me. You may be asked to provide system info, saves, settings, replays, crash reports, logs or other artifacts in case a bug appears elusive.

## AI use disclosure

I believe in responsible use of AI that is properly disclosed. Players should not be mislead about how exactly AI had been used in a game and in which areas of its development. This readme, website and majority of other user facing text has been written by hand - communication with other humans should not be delegated to AI.

However, the original goal of this project was to learn more about agentic development workflows and their limitations. Software development and game industry by extension are now changing extremely fast - I wanted to learn first hand about how frontier AI models will affect development/production and quality assurance of games in the near future, for better and worse. As such, almost **all features in this project were created using AI** for the purpose of limit testing, although under heavy human guidance and verification.

I wish only to ask players to hold projects using AI to higher standards, including this one, because justifying supposed time savings and productivity improvements only makes sense if players and the game as a product are benefiting from AI adoption the most.

## Legal and license

This project's own code is under the [MIT License](LICENSE.txt). It does not cover the original game, its files or its name - those belong to their respective owners. This project does not distribute any of the original game files - you need your own legally purchased copy.
