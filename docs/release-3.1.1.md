termwall 3.1.1: on the desktop a minute sooner after a logon, without Wallpaper Engine from the
installer on, updates by themselves if you want them, and a Vista theme.

## Starting at logon

Windows works through the programs under its Run key one after another; on a PC with many of them
termwall came more than a minute after the desktop. It is now a scheduled task of your user, which
starts with the logon. An update moves the old entry over, a start you switched off stays off, and
where Windows refuses the task the Run entry is used as before. `termwall autostart` shows how it
starts, `termwall autostart off` and `on` switch it; `termwall host on` uses the same way.

Task Manager's list of startup apps doesn't show scheduled tasks: look in `termwall settings`
(system) or `termwall autostart` instead.

## Without Wallpaper Engine or Lively

The installer has a checkbox: show termwall on the desktop, behind the icons. It is ticked when
neither of the two is on the PC, since nothing would show termwall there otherwise, and when you
update with it on. `termwall host off` takes it away again. A silent install (winget) leaves it off;
`termwall host on` switches it on.

An update now also brings back a running host, not only the server.

## Updates

`auto_update` in `termwall.toml` or `termwall settings`: `off` (the default, nothing is asked unless
you ask), `notify` (GitHub is asked once a day and the status line says when a version is out) or
`on` (and it installs itself, never while something is fullscreen). Only the installer's copy updates
itself, not a git clone or a package. `on` trusts the GitHub account termwall is released from: the
checksum comes from the same place as the file.

## theme = "vista"

Vista's colors, windows with glass frames over ribbons of light, and its logo unless you picked
another. The glass is also an effect of its own for any theme: `effects = ["aero"]`.

## Smaller things

- `termwall --help` starts with `termwall settings`; `--style` and the rest for scripts stay as they
  were, further down.
- The programs name themselves and their version in their properties.
- [Code signing policy](https://github.com/PantoYT/termwall/blob/main/docs/code-signing-policy.md): the downloads are still unsigned. Windows' Smart App
  Control can block them; [the README](https://github.com/PantoYT/termwall/blob/main/README.md#if-windows-blocks-it) says what that means.
