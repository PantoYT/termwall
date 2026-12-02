# Code signing policy

**Status: termwall's downloads are not signed yet.** Signing through SignPath Foundation is
prepared and will be applied for. This page says how it will work, and is in force from the first
signed release; its release notes will say so.

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

## What is signed

`termwall-setup-X.Y.Z.exe`, and inside it `termwall.exe`, `termwallw.exe` and the uninstaller.
They are built from this repository's source by
[GitHub Actions](../.github/workflows/release.yml) on GitHub's own machines, from a tag, and the
signature is made from that build's files. Nothing built on somebody's PC is signed. Each release
is approved by hand.

## Who

- Committers and reviewers: [PantoYT](https://github.com/PantoYT). Changes proposed by anybody
  else are reviewed before they are merged.
- Approvers of a signing: [PantoYT](https://github.com/PantoYT)

Both GitHub and SignPath accounts use two-factor authentication.

## Privacy

This program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it.

What it can be asked to do:

| asked by | what goes out |
|---|---|
| `termwall update`, `termwall version` | a request to GitHub's API for the latest release, with `termwall/VERSION` as the user agent; `update` then downloads the installer from GitHub |
| `auto_update = "notify"` or `"on"` in `termwall.toml` (`"off"` unless you change it) | the same request, once a day |
| `termwall share` | the page and the stats to phones on your own network that have the key; without your user name, computer name and IP |
| your own `[block.NAME]` with a `command`, with `experimental_commands = true` | whatever your command does |

GitHub's side of it is under
[GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).
The stats server answers only this PC (`127.0.0.1`), and only to a page that has its token.

## What the installer changes

Its own folder, the start at logon (a scheduled task of your user, or an entry under your user's
Run key), your user's PATH, and an entry in Wallpaper Engine's and Lively's lists if you have
them; with its checkbox, termwall on the desktop. It says so on its last page before installing.
Uninstalling (Windows' list of apps) takes all of it back.

## Reporting

A signed file that looks wrong: an [issue](https://github.com/PantoYT/termwall/issues) here, or
support@signpath.io for anything about the certificate.
