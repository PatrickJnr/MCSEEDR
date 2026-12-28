MCSEEDR for Windows
===================

Type a Minecraft seed. Walk through its world.

Start
-----
1. Unpack the whole zip into a folder of its own, for example
   Documents\MCSEEDR. All files have to stay together.
2. Double-click MCSEEDR.exe.
3. Type a seed, choose a version and press Load.

MCSEEDR is not signed, so Windows shows "Windows protected your PC" at the
first start. Choose "More info" and then "Run anyway". The download page
explains why: https://mcseedr.grimtech.co.uk/download/

The first time you use a version, MCSEEDR downloads its official game files
from Mojang, about 100 MB. After that it works offline.

You need Windows 10 or 11 and a graphics card that supports Direct3D 12.
You need neither Minecraft nor Java.

Updates
-------
MCSEEDR looks for a new version when it starts and shows a notice if there is
one. "Update and restart" downloads it, checks it and puts it into this
folder. Nothing is downloaded before you press that button. Your settings,
saved seeds and game files stay as they are.

The check can be switched off under Settings, Privacy. "Check for updates"
under Settings, About works at any time.

Good to know
------------
- F1 lists all keys. Ctrl+K finds structures, biomes, mobs and commands.
- F2 takes a picture. Pictures and maps go to Pictures\MCSEEDR.
- Settings, saved seeds and game files are in %LOCALAPPDATA%\MCSEEDR.
  A copy from the setup program uses the same folder.
- If the program ever stops by itself, it writes a log to that folder and
  shows you where. The log of the updater is
  %LOCALAPPDATA%\velopack\velopack_GrimTech.MCSEEDR.log.

Remove
------
Delete the folder with MCSEEDR.exe. If you used the setup program, uninstall
MCSEEDR in the Windows settings under Apps, or run the setup again and choose
Uninstall. Both leave your settings, saved seeds and game files. Delete %LOCALAPPDATA%\MCSEEDR to remove those too.

Command line
------------
mcseedr.exe in the folder "current" does the same work without a window:

    current\mcseedr.exe --help
    current\mcseedr.exe --ver 26.3 --seed dasboot --chunksize 16 --out map.png
    current\mcseedr.exe structures --version 26.3 --seed dasboot --kind village

Licence
-------
MCSEEDR is published under the MIT licence, see LICENSE in the folder
"current". The licences of the libraries are in THIRD_PARTY_NOTICES.md next
to it.

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG
OR MICROSOFT. Minecraft is a trademark of Mojang Synergies AB. The few data
tables that come from Minecraft are named in THIRD_PARTY_NOTICES.md.
