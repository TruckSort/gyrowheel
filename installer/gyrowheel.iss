[Setup]
AppName=GyroWheel
AppVersion=0.7
AppPublisher=Apex Brake Lab
DefaultDirName={autopf}\GyroWheel
DefaultGroupName=GyroWheel
OutputDir=..\dist
OutputBaseFilename=GyroWheel-Setup
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
WizardStyle=modern
UninstallDisplayIcon={app}\gyrowheel.exe

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear un acceso directo en el escritorio"

[Files]
Source: "..\target\release\gyrowheel.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\GyroWheel"; Filename: "{app}\gyrowheel.exe"
Name: "{autodesktop}\GyroWheel"; Filename: "{app}\gyrowheel.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\gyrowheel.exe"; Description: "Abrir GyroWheel"; Flags: nowait postinstall skipifsilent

[Code]
function InitializeSetup(): Boolean;
begin
  Result := True;
  if not RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\ViGEmBus') then
    MsgBox('GyroWheel necesita el driver ViGEmBus para crear el mando virtual. No lo encuentro instalado: instálalo antes de usar la aplicación.', mbInformation, MB_OK);
end;
