MCSEEDR for Windows
===================

Type a Minecraft seed. Walk through its world.

Start
-----
1. Unpack the whole folder. dxcompiler.dll has to stay next to the programs.
2. Double-click mcseedr-ui.exe.
3. Type a seed, choose a version and press Load.

The first time you use a version, MCSEEDR downloads its official game files
from Mojang, about 100 MB. After that it works offline.

You need Windows 10 or 11 and a graphics card that supports Direct3D 12.
You need neither Minecraft nor Java.

Good to know
------------
- F1 lists all keys. Ctrl+K finds structures, biomes, mobs and commands.
- F2 takes a picture. Pictures and maps go to Pictures\MCSEEDR.
- Settings, saved seeds and game files are in %LOCALAPPDATA%\MCSEEDR.
  Delete that folder to remove everything MCSEEDR has stored.
- If the program ever stops by itself, it writes a log to that folder and
  shows you where.

Command line
------------
mcseedr.exe does the same work without a window:

    mcseedr.exe --help
    mcseedr.exe --ver 26.3 --seed dasboot --chunksize 16 --out map.png
    mcseedr.exe structures --version 26.3 --seed dasboot --kind village

Licence
-------
MCSEEDR is published under the MIT licence, see LICENSE. The licences of the
libraries are in THIRD_PARTY_NOTICES.md.

No Minecraft files are part of this package. Minecraft is a trademark of
Mojang Synergies AB. MCSEEDR is not affiliated with Mojang or Microsoft.
