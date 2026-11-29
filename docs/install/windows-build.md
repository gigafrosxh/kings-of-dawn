# Windows-Build und Installer

Baut das Shipping-Spiel für Windows x64 und daraus einen Inno-Setup-Installer, der alles Nötige mitbringt: Spiel, Engine-Laufzeit, alle Kartendaten (Cliopatria-Atlas, Natural Earth, GEBCO, Köppen-Geiger) und die Visual-C++-Laufzeit (`vc_redist.x64.exe`, von UE 5.8 per `-prereqs` bereitgestellt), die der Installer still nachinstalliert, falls sie fehlt.

## Einmalig einrichten
1. Unreal Engine **5.8.4** (Epic Launcher), Visual Studio 2022 mit „Spieleentwicklung mit C++“ (MSVC v143, Windows SDK).
2. Rust über rustup; `rust-toolchain.toml` pinnt 1.100.0.
3. Git für Windows (bringt `bash`, `unzip`, `shasum` für `scripts/build-atlas.sh` mit). Das Paketskript ruft Git Bash direkt auf, nicht ein `bash` aus dem PATH (das ist oft WSL).
4. Python 3 (python.org, mit `py`-Launcher).
5. Inno Setup 6 (`ISCC.exe`).
6. Datencache neben dem Repo anlegen (gleiche Struktur wie auf macOS, Prüfsummen stehen in `data/sources/manifest.json`):
   - `data-cache\cliopatria-v0.2.2\cliopatria-v0.2.2.zip`
   - `data-cache\natural-earth-v5.1.2\ne_50m_land.geojson`
   - `data-cache\gebco-2026\gebco_2026_terrain_4096x2048_i16le.raw`
   - `data-cache\koppen-geiger-v2\koppen_geiger_1991_2020_3600x1800_u8.raw`

   Die beiden Raster sind abgeleitete Dateien. Sie werden vom Mac-Cache kopiert oder mit `scripts/build-gebco-terrain.sh` bzw. `scripts/build-koppen-climate.sh` neu erzeugt. Das Paketskript prüft ihre SHA-256.

## Bauen
In einem frischen Worktree am abgenommenen Commit (PowerShell):

```powershell
scripts\package-win.ps1 -UeRoot "C:\Program Files\Epic Games\UE_5.8" -CacheDir ..\data-cache\cliopatria-v0.2.2 -Version 0.3.0
```

Ergebnis in `unreal\Saved\Release`: `KingsOfDawn-v<Version>-windows-x64-shipping-setup.exe` und `SHA256SUMS-windows.txt`.

## Prüfen vor der Veröffentlichung
- Installer auf einem Windows-Rechner **ohne** Unreal/Visual Studio ausführen (oder in einer frischen VM): Die Laufzeitkomponenten müssen ohne Rückfrage installiert werden, Startmenü-Eintrag und optionale Desktop-Verknüpfung müssen vorhanden sein.
- Spiel starten: Szenarioauswahl, Atlas (`KingsOfDawn.exe -KodAtlasView -KodAtlasYear=1066`), Zoom (`-KodAtlasZoom=8 -KodAtlasLon=12.5 -KodAtlasLat=41.9`), Gelände (`-KodAtlasMode=terrain`), Klima (`-KodAtlasMode=climate`); Smoke-Tests `-KodFfiSmoke -nullrhi` und `-KodAtlasSmoke -nullrhi` müssen mit Exit 0 enden.
- Deinstallation über „Installierte Apps“ entfernt den Programmordner.

Der Installer ist nicht signiert; SmartScreen-Hinweis siehe `LIESMICH-Windows.txt`.
