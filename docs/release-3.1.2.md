termwall 3.1.2: starts on every Windows 10 and 11, also one without the Visual C++ runtime.

3.0.0 to 3.1.1 needed `VCRUNTIME140.dll`. It comes with the Visual C++ redistributable, which many
programs and games install, but not with Windows. On a PC without it termwall didn't start at all
("termwall.exe - System Error"), and its installer stopped at that message; a silent install (winget)
waited for somebody to click it. The runtime is now part of the programs, and nothing else has to be
installed.

If that happened to you: download the installer below. `termwall update` can't help there, because it
is the program that doesn't start.

Releases are now also tested on a Windows with that runtime taken away, and a build that needs a DLL
Windows doesn't have fails.
