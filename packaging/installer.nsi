Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh

!define EXE "UnrealHub.exe"
!define UNINSTALLER "Uninstall UnrealHub.exe"
!define NOTICES "THIRD-PARTY-LICENSES.txt"
!define REPOSITORY "https://github.com/Sami-Uysal/UnrealHub"
!define OLD_APP_GUID "25130afb-cdb0-512a-9dde-cafa8326ce4a"
!define KEY "Software\${OLD_APP_GUID}"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLD_APP_GUID}"
!define DEFAULT_DIR "$LOCALAPPDATA\Programs\UnrealHub"

Name "UnrealHub"
OutFile "${OUT}"
InstallDir "${DEFAULT_DIR}"
BrandingText "UnrealHub ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${FILE_VERSION}"
VIAddVersionKey ProductName "UnrealHub"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "UnrealHub Setup"
VIAddVersionKey CompanyName "Sami Uysal"
VIAddVersionKey LegalCopyright "Copyright (c) 2024 Sami Uysal, MIT License"

Var OldDir
Var AllUsersDir
Var Updated
Var ForceRun
Var MenuDir
Var DesktopDir
Var Local

!ifdef TEST
  Var Test
  !define ReadValue "!insertmacro ReadTest"
  !macro ReadTest VAR ROOT SUB NAME
    ReadINIStr ${VAR} "$Test\registry.ini" "${ROOT}\${SUB}" "${NAME}"
  !macroend
  !define WriteText "!insertmacro WriteTest"
  !define WriteNumber "!insertmacro WriteTest"
  !macro WriteTest SUB NAME VALUE
    WriteINIStr "$Test\registry.ini" "HKCU\${SUB}" "${NAME}" `${VALUE}`
  !macroend
  !define DeleteKey "!insertmacro DeleteTest"
  !macro DeleteTest SUB
    DeleteINISec "$Test\registry.ini" "HKCU\${SUB}"
  !macroend
!else
  !define ReadValue "!insertmacro ReadSystem"
  !macro ReadSystem VAR ROOT SUB NAME
    ReadRegStr ${VAR} ${ROOT} "${SUB}" "${NAME}"
  !macroend
  !define WriteText "!insertmacro WriteSystem"
  !macro WriteSystem SUB NAME VALUE
    WriteRegStr HKCU "${SUB}" "${NAME}" `${VALUE}`
  !macroend
  !define WriteNumber "!insertmacro WriteSystemNumber"
  !macro WriteSystemNumber SUB NAME VALUE
    WriteRegDWORD HKCU "${SUB}" "${NAME}" ${VALUE}
  !macroend
  !define DeleteKey "!insertmacro DeleteSystem"
  !macro DeleteSystem SUB
    DeleteRegKey HKCU "${SUB}"
  !macroend
!endif

!macro StartApp DIR
  !ifdef TEST
    FileOpen $0 "$Test\started" w
    FileWrite $0 "${DIR}\${EXE}"
    FileClose $0
  !else
    Exec '"${DIR}\${EXE}"'
  !endif
!macroend

!macro HasOption NAME VAR
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "${NAME}" $R1
  ${If} ${Errors}
    StrCpy ${VAR} 0
  ${Else}
    StrCpy ${VAR} 1
  ${EndIf}
!macroend

!macro Prepare
  SetRegView 64
  SetShellVarContext current
  !insertmacro HasOption "--updated" $Updated
  StrCpy $MenuDir "$SMPROGRAMS"
  StrCpy $DesktopDir "$DESKTOP"
  StrCpy $Local "$LOCALAPPDATA"
  !ifdef TEST
    ReadEnvStr $Test UNREALHUB_TEST
    ${If} $Test == ""
      SetErrorLevel 3
      Quit
    ${EndIf}
    StrCpy $MenuDir "$Test\menu"
    StrCpy $DesktopDir "$Test\desktop"
    StrCpy $Local "$Test\local"
  !endif
!macroend

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunApp
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString AppSection ${LANG_ENGLISH} "UnrealHub (required)"
LangString AppSection ${LANG_TURKISH} "UnrealHub (gerekli)"
LangString AppSection ${LANG_SIMPCHINESE} "UnrealHub（必需）"
LangString DesktopSection ${LANG_ENGLISH} "Desktop shortcut"
LangString DesktopSection ${LANG_TURKISH} "Masaüstü kısayolu"
LangString DesktopSection ${LANG_SIMPCHINESE} "桌面快捷方式"
LangString Running ${LANG_ENGLISH} "UnrealHub is still running. Quit it from its window or tray icon, then try again."
LangString Running ${LANG_TURKISH} "UnrealHub hâlâ çalışıyor. Penceresinden veya tepsi simgesinden çıkın, sonra yeniden deneyin."
LangString Running ${LANG_SIMPCHINESE} "UnrealHub 仍在运行。请从窗口或托盘图标退出，然后重试。"
LangString OldFailed ${LANG_ENGLISH} "The previous version could not be removed, so the installation was stopped."
LangString OldFailed ${LANG_TURKISH} "Önceki sürüm kaldırılamadı, bu yüzden kurulum durduruldu."
LangString OldFailed ${LANG_SIMPCHINESE} "无法移除旧版本，安装已停止。"
LangString WriteFailed ${LANG_ENGLISH} "The program files could not be written to this folder:"
LangString WriteFailed ${LANG_TURKISH} "Program dosyaları bu klasöre yazılamadı:"
LangString WriteFailed ${LANG_SIMPCHINESE} "无法将程序文件写入此文件夹："

!macro WaitClosedFunction PREFIX
  Function ${PREFIX}WaitClosed
    Exch $R2
    StrCpy $R3 0
    again:
    IfFileExists "$R2" 0 closed
    ClearErrors
    FileOpen $R4 "$R2" a
    IfErrors busy
    FileClose $R4
    Goto closed
    busy:
    ${If} ${Silent}
    ${AndIf} $R3 < 60
      IntOp $R3 $R3 + 1
      Sleep 500
      Goto again
    ${EndIf}
    ${If} $Updated == 1
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Running)" IDRETRY again
    ${Else}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Running)" /SD IDCANCEL IDRETRY again
    ${EndIf}
    SetErrorLevel 2
    Quit
    closed:
    ClearErrors
    Pop $R2
  FunctionEnd
!macroend
!insertmacro WaitClosedFunction ""
!insertmacro WaitClosedFunction "un."

Function RunApp
  !insertmacro StartApp "$INSTDIR"
FunctionEnd

Function Fail
  Exch $R2
  Delete "$INSTDIR\${EXE}.new"
  ${If} $Updated == 1
    MessageBox MB_OK|MB_ICONSTOP "$R2"
  ${Else}
    MessageBox MB_OK|MB_ICONSTOP "$R2" /SD IDOK
  ${EndIf}
  ${If} $ForceRun == 1
  ${AndIf} ${FileExists} "$OldDir\${EXE}"
    !insertmacro StartApp "$OldDir"
  ${EndIf}
  SetErrorLevel 2
  Quit
FunctionEnd

Section "$(AppSection)" AppSectionId
  SectionIn RO
  Push "$INSTDIR\${EXE}"
  Call WaitClosed
  ${If} $OldDir != ""
    Push "$OldDir\${EXE}"
    Call WaitClosed
  ${EndIf}

  ClearErrors
  SetOutPath "$INSTDIR"
  File "/oname=${EXE}.new" "${APP}"
  ${If} ${Errors}
    Push "$(WriteFailed) $INSTDIR"
    Call Fail
  ${EndIf}

  ${If} $OldDir != ""
  ${AndIf} ${FileExists} "$OldDir\resources\app.asar"
    Delete "$INSTDIR\${EXE}.new"
    SetOutPath "$PLUGINSDIR"
    ClearErrors
    CopyFiles /SILENT "$OldDir\${UNINSTALLER}" "$PLUGINSDIR\old-uninstaller.exe"
    ExecWait '"$PLUGINSDIR\old-uninstaller.exe" /S /KEEP_APP_DATA /currentuser --keep-shortcuts --updated _?=$OldDir' $0
    ${If} ${Errors}
    ${OrIf} $0 != 0
      Push "$(OldFailed)"
      Call Fail
    ${EndIf}
    Delete "$Local\unreal-hub-updater\installer.exe"
    ClearErrors
    SetOutPath "$INSTDIR"
    File "/oname=${EXE}.new" "${APP}"
  ${EndIf}

  Delete "$INSTDIR\${EXE}"
  ClearErrors
  Rename "$INSTDIR\${EXE}.new" "$INSTDIR\${EXE}"
  File "/oname=${NOTICES}" "${NOTICES_FILE}"
  File "/oname=LICENSE.txt" "..\LICENSE"
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"
  ${If} ${Errors}
    Push "$(WriteFailed) $INSTDIR"
    Call Fail
  ${EndIf}

  ${If} $AllUsersDir != ""
  ${AndIf} ${FileExists} "$AllUsersDir\resources\app.asar"
    !ifdef TEST
      WriteINIStr "$Test\registry.ini" "elevated" "uninstall" "$AllUsersDir"
    !else
      ExecShellWait "runas" "$AllUsersDir\${UNINSTALLER}" "/S /KEEP_APP_DATA /allusers --updated"
    !endif
  ${EndIf}

  ${WriteText} "${KEY}" "InstallLocation" "$INSTDIR"
  ${WriteText} "${KEY}" "KeepShortcuts" "true"
  ${WriteText} "${KEY}" "ShortcutName" "UnrealHub"
  ${WriteText} "${UNINSTALL_KEY}" "DisplayName" "UnrealHub"
  ${WriteText} "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  ${WriteText} "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  ${WriteText} "${UNINSTALL_KEY}" "Publisher" "Sami Uysal"
  ${WriteText} "${UNINSTALL_KEY}" "URLInfoAbout" "${REPOSITORY}"
  ${WriteText} "${UNINSTALL_KEY}" "HelpLink" "${REPOSITORY}/issues"
  ${WriteText} "${UNINSTALL_KEY}" "URLUpdateInfo" "${REPOSITORY}/releases"
  ${WriteText} "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  ${WriteText} "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALLER}" /currentuser'
  ${WriteText} "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALLER}" /currentuser /S'
  ${WriteNumber} "${UNINSTALL_KEY}" "NoModify" 1
  ${WriteNumber} "${UNINSTALL_KEY}" "NoRepair" 1
  SectionGetSize ${AppSectionId} $0
  ${WriteNumber} "${UNINSTALL_KEY}" "EstimatedSize" $0

  CreateDirectory "$MenuDir"
  CreateShortcut "$MenuDir\UnrealHub.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "$(DesktopSection)" DesktopSectionId
  CreateDirectory "$DesktopDir"
  CreateShortcut "$DesktopDir\UnrealHub.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "-run"
  ${If} $ForceRun == 1
  ${AndIf} ${Silent}
    !insertmacro StartApp "$INSTDIR"
  ${EndIf}
SectionEnd

Function .onInit
  InitPluginsDir
  !insertmacro Prepare
  !insertmacro HasOption "--force-run" $ForceRun
  System::Call 'kernel32::CreateMutex(p0, i0, t"${OLD_APP_GUID}") p.r0 ?e'
  Pop $0
  ${If} $0 = 183
    SetErrorLevel 2
    Quit
  ${EndIf}
  SectionGetSize ${AppSectionId} $0
  IntOp $0 $0 / 2
  SectionSetSize ${AppSectionId} $0
  ${ReadValue} $OldDir HKCU "${KEY}" "InstallLocation"
  ${ReadValue} $AllUsersDir HKLM "${KEY}" "InstallLocation"
  ${If} $INSTDIR == "${DEFAULT_DIR}"
  ${AndIf} $OldDir != ""
    StrCpy $INSTDIR $OldDir
  ${EndIf}
  !ifdef TEST
    ${If} $INSTDIR == "${DEFAULT_DIR}"
      StrCpy $INSTDIR "$Test\app"
    ${EndIf}
  !endif
  ${If} $OldDir != ""
  ${AndIfNot} ${FileExists} "$DesktopDir\UnrealHub.lnk"
    !insertmacro UnselectSection ${DesktopSectionId}
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro Prepare
FunctionEnd

Section "Uninstall"
  Push "$INSTDIR\${EXE}"
  Call un.WaitClosed
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.new"
  Delete "$INSTDIR\${NOTICES}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\${UNINSTALLER}"
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
  !insertmacro HasOption "--keep-shortcuts" $0
  ${If} $0 == 0
    Delete "$MenuDir\UnrealHub.lnk"
    Delete "$DesktopDir\UnrealHub.lnk"
  ${EndIf}
  ${DeleteKey} "${UNINSTALL_KEY}"
  ${DeleteKey} "${KEY}"
SectionEnd
