; Instalador do open-turzx para Windows (Inno Setup 6).
; Gerar: iscc /DVersao=0.1.5 /DBinario=..\..\target\release\open-turzx.exe packaging\windows\open-turzx.iss

#ifndef Versao
  #define Versao "0.1.5"
#endif
#ifndef Binario
  #define Binario "..\..\target\release\open-turzx.exe"
#endif

[Setup]
AppId={{6F4C2A1E-8B7D-4E35-9A0C-2D7E5B1F9C44}
AppName=open-turzx
AppVersion={#Versao}
AppPublisher=open-turzx
DefaultDirName={autopf}\open-turzx
DefaultGroupName=open-turzx
UninstallDisplayIcon={app}\open-turzx.exe
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=open-turzx-{#Versao}-windows-x64-setup
SetupIconFile=open-turzx.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Instala só para o usuário quando não for administrador.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
; Na bandeja, o pedido comum de fechar só esconde a janela: força o encerramento
; para atualizar ou desinstalar.
CloseApplications=force

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "iniciar"; Description: "Abrir com o Windows"; GroupDescription: "Inicialização:"; Flags: unchecked

[Files]
Source: "{#Binario}"; DestDir: "{app}"; DestName: "open-turzx.exe"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{group}\open-turzx"; Filename: "{app}\open-turzx.exe"
Name: "{group}\{cm:UninstallProgram,open-turzx}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\open-turzx"; Filename: "{app}\open-turzx.exe"; Tasks: desktopicon

[Registry]
; O mesmo valor que o app grava em Configurações → Iniciar com o sistema.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "open-turzx"; ValueData: """{app}\open-turzx.exe"" --minimizado"; Flags: uninsdeletevalue; Tasks: iniciar

[Run]
Filename: "{app}\open-turzx.exe"; Description: "{cm:LaunchProgram,open-turzx}"; Flags: nowait postinstall skipifsilent
