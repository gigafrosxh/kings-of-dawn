; Kings of Dawn – Windows installer (Inno Setup 6).
; Built by scripts\package-win.ps1:
;   ISCC /DAppVersion=0.3.0 /DStageDir=...\StagedBuilds\Windows /DOutputDir=... /DOutputName=... KingsOfDawn.iss
; Installs the self-contained staged Shipping build (engine runtime, statically linked
; Rust core, all map data in the pak) and silently runs the Visual C++ runtime installer
; staged by BuildCookRun -prereqs (UE 5.8: vc_redist.x64.exe), which skips itself when present.

#ifndef AppVersion
  #error AppVersion is required (/DAppVersion=x.y.z)
#endif
#ifndef StageDir
  #error StageDir is required (/DStageDir=...)
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef OutputName
  #define OutputName "KingsOfDawn-v" + AppVersion + "-windows-x64-shipping-setup"
#endif

[Setup]
AppId={{6F1C2B9E-6A4D-4E1B-9F3C-2C7D8A5E4B10}
AppName=Kings of Dawn
AppVersion={#AppVersion}
AppVerName=Kings of Dawn {#AppVersion}
AppPublisher=Kings of Dawn
AppPublisherURL=https://github.com/gigafrosxh/kings-of-dawn
AppSupportURL=https://github.com/gigafrosxh/kings-of-dawn/issues
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\Kings of Dawn
DefaultGroupName=Kings of Dawn
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\KingsOfDawn.exe
UninstallDisplayName=Kings of Dawn {#AppVersion}
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=admin
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
InfoBeforeFile={#StageDir}\LIESMICH.txt

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: "Manifest_*.txt,vc_redist.arm64.exe"

[Icons]
Name: "{group}\Kings of Dawn"; Filename: "{app}\KingsOfDawn.exe"
Name: "{group}\Liesmich"; Filename: "{app}\LIESMICH.txt"
Name: "{group}\{cm:UninstallProgram,Kings of Dawn}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Kings of Dawn"; Filename: "{app}\KingsOfDawn.exe"; Tasks: desktopicon

[Run]
; Engine prerequisites: Visual C++ 2015-2022 runtime (x64); a no-op when it is already installed.
Filename: "{app}\Engine\Extras\Redist\en-us\vc_redist.x64.exe"; Parameters: "/install /quiet /norestart"; \
  StatusMsg: "Laufzeitkomponenten werden installiert …"; Flags: waituntilterminated
Filename: "{app}\KingsOfDawn.exe"; Description: "{cm:LaunchProgram,Kings of Dawn}"; Flags: nowait postinstall skipifsilent
