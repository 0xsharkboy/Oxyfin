Oxyfin for Windows
==================

Oxyfin is a native Jellyfin desktop client.
https://github.com/0xsharkboy/Oxyfin

Running
-------

Extract the whole folder, then run oxyfin.exe. Keep libmpv-2.dll next to it: it
plays the videos. Nothing else needs to be installed. Windows 10 or later, 64-bit.

This build is not signed, so Windows SmartScreen may warn the first time: choose
"More info", then "Run anyway".

Files
-----

- Settings: %APPDATA%\Oxyfin\oxyfin\config
- Logs: %APPDATA%\Oxyfin\oxyfin\data\logs
- Cache: %LOCALAPPDATA%\Oxyfin\oxyfin\cache
- The access token is kept in the Windows Credential Manager.

To remove Oxyfin, delete this folder and the folders above.

License
-------

Oxyfin is free software under the GNU General Public License version 3, in
LICENSE.txt. libmpv-2.dll is a build of mpv (https://mpv.io) and FFmpeg by
shinchiro (https://github.com/shinchiro/mpv-winbuild-cmake), under the GPL.

The licenses folder holds THIRD-PARTY-NOTICES.txt, which lists what Oxyfin bundles, the
license texts of those components and of the Rust crates linked into oxyfin.exe, and a
NOTICE.txt about libmpv-2.dll.
