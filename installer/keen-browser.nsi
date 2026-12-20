; Keen Browser - skrip installer NSIS.
; Pasang per-pengguna (tanpa admin) ke %LOCALAPPDATA%\Programs\KeenBrowser,
; shortcut desktop + Start Menu, uninstaller, dan pendaftaran sebagai
; browser pilihan di Pengaturan > Aplikasi default Windows.
; Berkas payload disiapkan build-installer.sh/.ps1 ke folder payload\.

Unicode True
!include "MUI2.nsh"
!include "LogicLib.nsh"

!define APPNAME "Keen Browser"
!define APPVERSION "0.1.0"
!define PUBLISHER "Keen"
!define EXENAME "KeenBrowser.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KeenBrowser"

Name "${APPNAME}"
OutFile "..\dist\Keen-Browser-Setup-v${APPVERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\KeenBrowser"
InstallDirRegKey HKCU "Software\KeenBrowser" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APPNAME} ${APPVERSION} - ringan, tanpa telemetri"

VIProductVersion "${APPVERSION}.0"
VIAddVersionKey "ProductName" "${APPNAME}"
VIAddVersionKey "FileDescription" "Installer ${APPNAME}"
VIAddVersionKey "FileVersion" "${APPVERSION}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "MIT"

!define MUI_ICON "..\assets\keen.ico"
!define MUI_UNICON "..\assets\keen.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXENAME}"
!define MUI_FINISHPAGE_RUN_TEXT "Jalankan ${APPNAME} sekarang"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Indonesian"
!insertmacro MUI_LANGUAGE "English"

; Periksa WebView2 Runtime; bila tidak ada, tawarkan halaman unduh Microsoft.
; Instalasi tetap dilanjutkan karena runtime bisa dipasang sesudahnya.
Function CheckWebView2
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
    MessageBox MB_YESNO|MB_ICONEXCLAMATION \
      "Microsoft Edge WebView2 Runtime belum terdeteksi.$\r$\n$\r$\nKeen Browser membutuhkannya (sudah termasuk di Windows 10/11 yang terbarui). Buka halaman unduh Microsoft sekarang?$\r$\n$\r$\nInstalasi Keen Browser tetap dilanjutkan." \
      /SD IDNO IDYES open_download IDNO done
    open_download:
      ExecShell "open" "https://developer.microsoft.com/microsoft-edge/webview2/"
    done:
  ${EndIf}
FunctionEnd

Section "${APPNAME} (wajib)" SecMain
  SectionIn RO
  Call CheckWebView2
  SetOutPath "$INSTDIR"

  ; Bila versi lama sedang berjalan, berkasnya dikunci Windows.
  ; Rename tetap diizinkan, jadi geser dulu lalu tulis yang baru.
  Delete /REBOOTOK "$INSTDIR\${EXENAME}.old"
  Delete /REBOOTOK "$INSTDIR\WebView2Loader.dll.old"
  IfFileExists "$INSTDIR\${EXENAME}" 0 +2
    Rename "$INSTDIR\${EXENAME}" "$INSTDIR\${EXENAME}.old"
  IfFileExists "$INSTDIR\WebView2Loader.dll" 0 +2
    Rename "$INSTDIR\WebView2Loader.dll" "$INSTDIR\WebView2Loader.dll.old"

  File "/oname=${EXENAME}" "payload\${EXENAME}"
  File /nonfatal "payload\WebView2Loader.dll"
  File "payload\README.md"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\KeenBrowser" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APPVERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXENAME},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" 900
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Shortcut di desktop" SecDesktop
  SetOutPath "$INSTDIR"
  CreateShortcut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXENAME}" "" "$INSTDIR\${EXENAME}" 0
SectionEnd

Section "Shortcut di Start Menu" SecStartMenu
  SetOutPath "$INSTDIR"
  CreateDirectory "$SMPROGRAMS\${APPNAME}"
  CreateShortcut "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk" "$INSTDIR\${EXENAME}" "" "$INSTDIR\${EXENAME}" 0
  CreateShortcut "$SMPROGRAMS\${APPNAME}\Uninstall ${APPNAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\Uninstall.exe" 0
SectionEnd

Section "Daftarkan sebagai browser pilihan" SecRegister
  ; Membuat Keen Browser muncul di Pengaturan > Aplikasi > Aplikasi default.
  ; Windows tidak mengizinkan installer menjadikannya default secara diam-diam,
  ; pengguna yang memilih sendiri di Pengaturan.
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser" "" "${APPNAME}"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\DefaultIcon" "" "$INSTDIR\${EXENAME},0"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\shell\open\command" "" '"$INSTDIR\${EXENAME}"'
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities" "ApplicationName" "${APPNAME}"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities" "ApplicationDescription" "Browser Windows ringan berbahasa Rust"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities" "ApplicationIcon" "$INSTDIR\${EXENAME},0"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\StartMenu" "StartMenuInternet" "KeenBrowser"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\URLAssociations" "http" "KeenBrowserURL"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\URLAssociations" "https" "KeenBrowserURL"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\FileAssociations" ".htm" "KeenBrowserHTML"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\FileAssociations" ".html" "KeenBrowserHTML"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\FileAssociations" ".shtml" "KeenBrowserHTML"
  WriteRegStr HKCU "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities\FileAssociations" ".xhtml" "KeenBrowserHTML"
  WriteRegStr HKCU "Software\RegisteredApplications" "KeenBrowser" "Software\Clients\StartMenuInternet\KeenBrowser\Capabilities"

  WriteRegStr HKCU "Software\Classes\KeenBrowserURL" "" "${APPNAME} URL"
  WriteRegStr HKCU "Software\Classes\KeenBrowserURL" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\KeenBrowserURL\DefaultIcon" "" "$INSTDIR\${EXENAME},0"
  WriteRegStr HKCU "Software\Classes\KeenBrowserURL\shell\open\command" "" '"$INSTDIR\${EXENAME}" "%1"'

  WriteRegStr HKCU "Software\Classes\KeenBrowserHTML" "" "Dokumen HTML"
  WriteRegStr HKCU "Software\Classes\KeenBrowserHTML\DefaultIcon" "" "$INSTDIR\${EXENAME},0"
  WriteRegStr HKCU "Software\Classes\KeenBrowserHTML\shell\open\command" "" '"$INSTDIR\${EXENAME}" "%1"'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Program Keen Browser dan uninstaller."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Buat shortcut Keen Browser di desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartMenu} "Buat shortcut Keen Browser dan uninstall di Start Menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecRegister} "Munculkan Keen Browser di Pengaturan > Aplikasi default agar bisa dipilih sebagai browser utama."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$DESKTOP\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\Uninstall ${APPNAME}.lnk"
  RMDir "$SMPROGRAMS\${APPNAME}"

  Delete /REBOOTOK "$INSTDIR\${EXENAME}"
  Delete /REBOOTOK "$INSTDIR\${EXENAME}.old"
  Delete /REBOOTOK "$INSTDIR\WebView2Loader.dll"
  Delete /REBOOTOK "$INSTDIR\WebView2Loader.dll.old"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Clients\StartMenuInternet\KeenBrowser"
  DeleteRegKey HKCU "Software\Classes\KeenBrowserURL"
  DeleteRegKey HKCU "Software\Classes\KeenBrowserHTML"
  DeleteRegValue HKCU "Software\RegisteredApplications" "KeenBrowser"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\KeenBrowser"

  MessageBox MB_YESNO|MB_ICONQUESTION \
    "Hapus juga data Keen Browser (bookmark, riwayat, cookie) di $APPDATA\KeenBrowser?$\r$\n$\r$\nPilih No bila ingin menyimpannya untuk pemasangan berikutnya." \
    /SD IDNO IDYES remove_data IDNO keep_data
  remove_data:
    RMDir /r "$APPDATA\KeenBrowser"
  keep_data:
SectionEnd
