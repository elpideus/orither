; Orither leaves programs running from its folder: adb's server, which it starts to reach a phone
; over USB and which outlives it, and the WhatsApp helper, which ends a moment after Orither. They
; hold their files open, so an update could not replace them ("Error opening file for writing")
; and an uninstall could not remove them. Only those in Orither's folder are stopped; another adb,
; such as Android Studio's, is left alone. The folder reaches PowerShell in the environment, as a
; name such as O'Brien would end a quoted string early. A first installation has neither program, so
; it does not wait for PowerShell, which takes seconds the first time.
!macro ORITHER_STOP_OWN
  ; Orither goes first, asked about as the installer does later: while it runs, it starts adb's
  ; server again within seconds of its being stopped, which then stays and holds its files.
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${If} ${FileExists} "$INSTDIR\adb\adb.exe"
  ${OrIf} ${FileExists} "$INSTDIR\orither-whatsapp.exe"
    System::Call 'kernel32::SetEnvironmentVariable(t "ORITHER_DIR", t "$INSTDIR")'
    nsExec::Exec `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$own = (Join-Path $$env:ORITHER_DIR 'adb\adb.exe'), (Join-Path $$env:ORITHER_DIR 'orither-whatsapp.exe'); Get-Process adb, orither-whatsapp -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.Replace('\\?\', '') -in $$own } | Stop-Process -Force; Start-Sleep -Milliseconds 300"`
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro ORITHER_STOP_OWN
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro ORITHER_STOP_OWN
!macroend

; The phone's apps that were added to the Start menu open nothing without Orither, and its camera in
; this person's list of cameras (hardware/registered.rs) shows nothing. An update uninstalls too, and
; leaves them. While a program films it holds the camera's file, which then stays behind, since only
; an administrator may have Windows remove a file at the next start. Nothing points to it any more.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    RMDir /r "$SMPROGRAMS\Orither apps"
    DeleteRegKey HKCU "Software\Classes\CLSID\{860BB310-5D01-11D0-BD3B-00A0C911CE86}\Instance\{8A89E45E-5287-4C34-853E-5E7C837609B2}"
    DeleteRegKey HKCU "Software\Classes\CLSID\{8A89E45E-5287-4C34-853E-5E7C837609B2}"
    RMDir /r "$LOCALAPPDATA\dev.orither.desktop\camera"
    ; What Orither registers so that a click on a notification reaches it (src/activation.rs).
    DeleteRegKey HKCU "Software\Classes\CLSID\{58C461D2-C2CD-4BDE-B4E1-5842F14BA450}"
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\${BUNDLEID}"
  ${EndIf}
!macroend
