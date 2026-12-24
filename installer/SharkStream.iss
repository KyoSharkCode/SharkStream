; Instalador de SharkStream para Windows (Inno Setup 6).
;
; Lo compila la integración continua (.github/workflows/build.yml) a partir de la carpeta
; de la aplicación (bin, core y data del motor, con SharkStream.exe en bin\64bit, y los
; textos legales) y del instalador del Visual C++ Redistributable de Microsoft:
;   iscc /DAppVersion=0.1.1 /DSourceDir=<carpeta> /DVCRedist=<vc_redist.x64.exe> /DOutputDir=<salida> SharkStream.iss
;
; Como SharkTools, se instala para el usuario (sin permisos de administrador), así
; SharkTools puede instalarla y actualizarla sin avisos de Windows. Lo único que pide
; permiso es el Visual C++ Redistributable, y solo si el PC no lo tiene.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\SharkStream"
#endif
#ifndef VCRedist
  #define VCRedist "..\dist\vc_redist.x64.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
; Identificador fijo: con él, una versión nueva sustituye a la anterior (y SharkTools la
; reconoce en su catálogo).
AppId={{6C724651-FB0A-4785-8A0A-A80AEDA8DAEF}
AppName=SharkStream
AppVersion={#AppVersion}
AppVerName=SharkStream {#AppVersion}
AppPublisher=KyoSumiVT
AppCopyright=Copyright (C) 2026 KyoSumiVT
AppPublisherURL=https://kyosharkcode.github.io/SharkStream/
AppSupportURL=https://github.com/KyoSharkCode/SharkStream/issues
AppUpdatesURL=https://kyosharkcode.github.io/SharkStream/
DefaultDirName={autopf}\SharkStream
; Every Shark app goes into the "SharkApps" folder of the Start menu.
DefaultGroupName=SharkApps
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir={#OutputDir}
OutputBaseFilename=SharkStream-{#AppVersion}-Setup
SetupIconFile=..\assets\icons\sharkstream.ico
UninstallDisplayIcon={app}\bin\64bit\SharkStream.exe
UninstallDisplayName=SharkStream
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Si SharkStream está abierta, pregunta antes de cerrarla: podría estar en directo.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.Escritorio=Crear un acceso directo en el escritorio
en.Escritorio=Create a desktop shortcut
es.Accesos=Accesos directos:
en.Accesos=Shortcuts:
es.Abrir=Abrir SharkStream
en.Abrir=Open SharkStream
es.InstalandoVC=Instalando el Visual C++ Redistributable de Microsoft…
en.InstalandoVC=Installing the Microsoft Visual C++ Redistributable…

[Tasks]
Name: "escritorio"; Description: "{cm:Escritorio}"; GroupDescription: "{cm:Accesos}"; Flags: unchecked

[InstallDelete]
; Versions before 0.1.3 left a loose shortcut in the Start menu: it now lives in SharkApps.
Type: files; Name: "{autoprograms}\SharkStream.lnk"
; And the legal texts of the engine in the main folder: they are now in licenses.
Type: files; Name: "{app}\LICENCIA-OBS.txt"
Type: files; Name: "{app}\AUTORES-OBS.txt"
Type: files; Name: "{app}\VERSION-MOTOR.txt"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion
; Solo se copia (a una carpeta temporal) si el PC no lo tiene.
Source: "{#VCRedist}"; DestDir: "{tmp}"; DestName: "vc_redist.x64.exe"; Flags: deleteafterinstall; Check: FaltaVCRedist

[Icons]
Name: "{group}\SharkStream"; Filename: "{app}\bin\64bit\SharkStream.exe"; WorkingDir: "{app}\bin\64bit"; AppUserModelID: "KyoSumiVT.SharkStream"
Name: "{autodesktop}\SharkStream"; Filename: "{app}\bin\64bit\SharkStream.exe"; WorkingDir: "{app}\bin\64bit"; AppUserModelID: "KyoSumiVT.SharkStream"; Tasks: escritorio

[Run]
; El motor lo necesita. Pide permiso de administrador (es de todo el PC) y no reinicia.
Filename: "{tmp}\vc_redist.x64.exe"; Parameters: "/install /passive /norestart"; StatusMsg: "{cm:InstalandoVC}"; Flags: shellexec waituntilterminated; Verb: "runas"; Check: FaltaVCRedist
Filename: "{app}\bin\64bit\SharkStream.exe"; Description: "{cm:Abrir}"; Flags: nowait postinstall skipifsilent
; SharkStream updating itself: it opens again. SharkTools also installs in silence, but
; does not ask for it.
Filename: "{app}\bin\64bit\SharkStream.exe"; Flags: nowait runasoriginaluser skipifnotsilent; Check: AskedToOpen

[Code]
{ Whether SharkStream started this installer to update itself (src/update.rs). }
function AskedToOpen: Boolean;
begin
  Result := ExpandConstant('{param:ABRIR|0}') = '1';
end;

{ Si el Visual C++ Redistributable de 64 bits (2015 o posterior) ya está instalado. }
function FaltaVCRedist: Boolean;
var
  Instalado: Cardinal;
begin
  Result := not (RegQueryDWordValue(HKLM64, 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Installed', Instalado)
    and (Instalado = 1));
end;
