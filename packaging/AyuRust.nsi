; Build only through Make-Setup.ps1 from a verified public ZIP.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS all
SetCompressor /SOLID zlib
CRCCheck force
SetDatablockOptimize on
ShowInstDetails show
ShowUninstDetails show
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!ifndef PACKAGE
    !error "Use Make-Setup.ps1."
!endif

!ifdef TEST_ROOT
    !define PRODUCT "AyuRust Setup Test"
    !define REGKEY "Software\AyuRustSetupTests\${TEST_ID}"
    !define HOME "${TEST_ROOT}\Программы\AyuRust"
    !define MENU "${TEST_ROOT}\Меню\AyuRust"
    !define DESK "${TEST_ROOT}\Рабочий стол"
!else
    !define PRODUCT "AyuRust"
    !define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\AyuRust.Desktop"
    !define HOME "$LOCALAPPDATA\Programs\AyuRust"
    !define MENU "$SMPROGRAMS\AyuRust"
    !define DESK "$DESKTOP"
!endif
!define OWNER "AyuRust.Client.PerUser.1"
!define TARGET "${HOME}\current"
!define LINK "${MENU}\AyuRust.lnk"
!define SHORTCUT "${DESK}\AyuRust.lnk"
Name "${PRODUCT}"
OutFile "${OUTPUT}"
InstallDir "${TARGET}"
BrandingText "AyuRust  ${VERSION}  ·  Windows x64"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} · Установка для текущего пользователя"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "LegalCopyright" "AyuRust Contributors"
!define MUI_ICON "${ICONFILE}"
!define MUI_UNICON "${ICONFILE}"
!define MUI_ABORTWARNING
!define MUI_UNABORTWARNING
!define MUI_PAGE_HEADER_TEXT "Установить AyuRust ${VERSION}"
!define MUI_PAGE_HEADER_SUBTEXT "Предварительная версия для Windows x64"
!define MUI_COMPONENTSPAGE_TEXT_TOP "Установка для текущего пользователя. При обновлении закройте AyuRust. Профили и настройки сохранятся."
!define MUI_COMPONENTSPAGE_TEXT_COMPLIST "Выберите компоненты"
!define MUI_COMPONENTSPAGE_SMALLDESC
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "AyuRust установлен"
!define MUI_FINISHPAGE_TEXT "Для входа в Telegram понадобятся API ID и API hash вашего приложения. Подсказка открывается клавишей F1.$\r$\n$\r$\nДемо можно открыть без учётной записи из меню «Пуск»."
!define MUI_FINISHPAGE_RUN "$INSTDIR\AyuRust.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Запустить AyuRust"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "AyuRust будет удалён только для текущего пользователя. Профили, настройки и загруженные файлы останутся на этом компьютере. Чтобы завершить сеанс, выйдите из аккаунта до удаления программы."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"

Var Stage
Var Backup
Var Previous
Var LinkName
Var LinkCopy
Var Same
Var Marker

!macro StopSetup code reason
    SetErrorLevel ${code}
    MessageBox MB_OK|MB_ICONSTOP "${reason}" /SD IDOK
    Quit
!macroend

!macro RemovePayload path
    Delete "${path}\AyuRust.exe"
    Delete "${path}\Demo.cmd"
    Delete "${path}\НАЧАТЬ.txt"
    Delete "${path}\START-HERE.txt"
    Delete "${path}\Install-AyuEmoji.ps1"
    Delete "${path}\LICENSE.txt"
    Delete "${path}\RUST-LIBRARY.html"
    Delete "${path}\THIRD-PARTY.txt"
    Delete "${path}\Uninstall.exe"
    Delete "${path}\menu.link"
    Delete "${path}\desktop.link"
    Delete "${path}\demo.link"
    Delete "${path}\install.id"
    RMDir "${path}"
!macroend

!macro Shared prefix init
Function ${prefix}CheckRoot
    SetShellVarContext current
    SetRegView 64
    ; No /D overrides. In particular never accept the profile folder as a target.
    StrCpy $INSTDIR "${TARGET}"
    StrCpy $Previous 0
    System::Call 'kernel32::GetFileAttributesW(w "${HOME}") i .r0'
    ${If} $0 != -1
        IntOp $1 $0 & 0x400
        ${If} $1 != 0
            !insertmacro StopSetup 10 "Папка программы является ссылкой. Путь не изменён."
        ${EndIf}
    ${EndIf}
    ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
    ${If} $0 != ""
    ${AndIf} $0 != $INSTDIR
        !insertmacro StopSetup 10 "Обнаружена другая установка AyuRust. Она не будет заменена."
    ${EndIf}
    System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i .r0'
    ${If} $0 == -1
        Return
    ${EndIf}
    IntOp $1 $0 & 0x400
    ${If} $1 != 0
        !insertmacro StopSetup 10 "Папка установки является ссылкой. Путь не изменён."
    ${EndIf}
    StrCpy $Marker ""
    ClearErrors
    FileOpen $0 "$INSTDIR\install.id" r
    ${IfNot} ${Errors}
        FileRead $0 $Marker
        FileClose $0
    ${EndIf}
    ${If} $Marker != "${OWNER}"
        !insertmacro StopSetup 10 "Папка $INSTDIR занята. Существующие файлы не изменены."
    ${EndIf}
    StrCpy $Previous 1
    ${If} ${FileExists} "$INSTDIR\AyuRust.exe"
        System::Call 'kernel32::CreateFileW(w "$INSTDIR\AyuRust.exe", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p .r0'
        ${If} $0 == -1
            !insertmacro StopSetup 11 "Закройте AyuRust, в том числе в области уведомлений, и повторите попытку."
        ${EndIf}
        System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
FunctionEnd

Function ${init}
    ${IfNot} ${RunningX64}
        !insertmacro StopSetup 12 "Для AyuRust требуется 64-разрядная Windows."
    ${EndIf}
    Call ${prefix}CheckRoot
FunctionEnd
!macroend
!insertmacro Shared "" ".onInit"
!insertmacro Shared "un." "un.onInit"

; Refuse to move a folder that contains anything besides known program files.
; Uninstall can still remove just our own files in a mixed folder.
Function CheckUpdate
    ${If} $Previous != 1
        Return
    ${EndIf}
    ClearErrors
    FindFirst $0 $1 "$INSTDIR\*"
    ${If} ${Errors}
        !insertmacro StopSetup 17 "Не удалось проверить папку установки."
    ${EndIf}
    ${DoWhile} $1 != ""
        ${If} $1 != "."
        ${AndIf} $1 != ".."
            System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\$1") i .r2'
            IntOp $2 $2 & 0x410
            ${If} $2 != 0
                Goto unknown
            ${EndIf}
            ${If} $1 != "AyuRust.exe"
            ${AndIf} $1 != "Demo.cmd"
            ${AndIf} $1 != "НАЧАТЬ.txt"
            ${AndIf} $1 != "START-HERE.txt"
            ${AndIf} $1 != "LICENSE.txt"
            ${AndIf} $1 != "THIRD-PARTY.txt"
            ${AndIf} $1 != "RUST-LIBRARY.html"
            ${AndIf} $1 != "Install-AyuEmoji.ps1"
            ${AndIf} $1 != "Uninstall.exe"
            ${AndIf} $1 != "install.id"
            ${AndIf} $1 != "menu.link"
            ${AndIf} $1 != "desktop.link"
            ${AndIf} $1 != "demo.link"
                Goto unknown
            ${EndIf}
        ${EndIf}
        FindNext $0 $1
    ${Loop}
    FindClose $0
    Return
unknown:
    FindClose $0
    !insertmacro StopSetup 17 "В папке $INSTDIR есть дополнительные файлы. Перенесите их в другую папку перед обновлением."
FunctionEnd

!define DEMOLINK "${MENU}\AyuRust Demo.lnk"
; Create missing shortcuts only. Keep a byte-for-byte reference for uninstall
; so a replacement with the same name is always left alone.
!macro AddLink destination arguments record
    ${IfNot} ${FileExists} "${destination}"
        ClearErrors
        CreateShortcut "${destination}" "$INSTDIR\AyuRust.exe" "${arguments}" "$INSTDIR\AyuRust.exe" 0
        ${IfNot} ${Errors}
            System::Call 'kernel32::CopyFileW(w "${destination}", w "$INSTDIR\${record}.link", i 1)'
        ${EndIf}
    ${EndIf}
!macroend

Section "AyuRust  ·  Windows x64" Client
    SectionIn RO
    Call CheckRoot
    Call CheckUpdate
    ClearErrors
    CreateDirectory "${HOME}"
    GetTempFileName $Stage "${HOME}"
    ${If} ${Errors}
        !insertmacro StopSetup 13 "Не удаётся подготовить папку установки."
    ${EndIf}
    Delete "$Stage"
    CreateDirectory "$Stage"
    ${If} ${Errors}
        !insertmacro StopSetup 13 "Не удаётся создать папку установки."
    ${EndIf}
    SetOutPath "$Stage"
    ${If} ${Errors}
        RMDir "$Stage"
        !insertmacro StopSetup 13 "Папка установки недоступна для записи."
    ${EndIf}
    ClearErrors
    SetOverwrite off
    File "${PACKAGE}\AyuRust.exe"
    File "${PACKAGE}\Demo.cmd"
    File "${PACKAGE}\НАЧАТЬ.txt"
    File "${PACKAGE}\START-HERE.txt"
    File "${PACKAGE}\LICENSE.txt"
    File "${PACKAGE}\RUST-LIBRARY.html"
    File "${PACKAGE}\THIRD-PARTY.txt"
    File "${PACKAGE}\Install-AyuEmoji.ps1"
    WriteUninstaller "$Stage\Uninstall.exe"
    FileOpen $0 "$Stage\install.id" w
    FileWrite $0 "${OWNER}"
    FileClose $0
    SetOutPath "$TEMP"
    ${If} ${Errors}
        !insertmacro RemovePayload "$Stage"
        !insertmacro StopSetup 14 "Не удалось распаковать файлы AyuRust."
    ${EndIf}

    StrCpy $Backup ""
    ${If} $Previous == 1
        ClearErrors
        GetTempFileName $Backup "${HOME}"
        ${IfNot} ${Errors}
            Delete "$Backup"
            Rename "$INSTDIR" "$Backup"
        ${EndIf}
        ${If} ${Errors}
            !insertmacro RemovePayload "$Stage"
            !insertmacro StopSetup 15 "Не удалось переместить предыдущую версию. Закройте AyuRust и повторите попытку."
        ${EndIf}
    ${EndIf}
    ClearErrors
    Rename "$Stage" "$INSTDIR"
    ${If} ${Errors}
        ${If} $Backup != ""
            Rename "$Backup" "$INSTDIR"
        ${EndIf}
        !insertmacro RemovePayload "$Stage"
        !insertmacro StopSetup 15 "Не удалось заменить файлы AyuRust."
    ${EndIf}

    ClearErrors
    WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${REGKEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${REGKEY}" "Publisher" "AyuRust Contributors"
    WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\AyuRust.exe,0"
    WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${REGKEY}" "EstimatedSize" ${INSTALL_KB}
    WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Запись в списке приложений не создана. Удалить AyuRust можно через $INSTDIR\Uninstall.exe." /SD IDOK
    ${EndIf}
    ${If} $Backup != ""
        ${If} ${FileExists} "$Backup\menu.link"
            Rename "$Backup\menu.link" "$INSTDIR\menu.link"
        ${EndIf}
        ${If} ${FileExists} "$Backup\demo.link"
            Rename "$Backup\demo.link" "$INSTDIR\demo.link"
        ${EndIf}
        ${If} ${FileExists} "$Backup\desktop.link"
            Rename "$Backup\desktop.link" "$INSTDIR\desktop.link"
        ${EndIf}
        !insertmacro RemovePayload "$Backup"
    ${EndIf}
    SetOutPath "$INSTDIR"
    CreateDirectory "${MENU}"
    !insertmacro AddLink "${LINK}" "" "menu"
    !insertmacro AddLink "${DEMOLINK}" "--demo --local-emoji" "demo"
SectionEnd

!ifdef TEST_ROOT
Section "Ярлык на рабочем столе" Desktop
!else
Section /o "Ярлык на рабочем столе" Desktop
!endif
    !insertmacro AddLink "${SHORTCUT}" "" "desktop"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${Client} "Клиент и деморежим в меню «Пуск». Папка программы — $INSTDIR."
    !insertmacro MUI_DESCRIPTION_TEXT ${Desktop} "Добавить ярлык AyuRust. Установщик оставит существующий ярлык без изменений."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.RemoveLink
    StrCpy $Same 0
    ClearErrors
    FileOpen $0 "$LinkCopy" r
    ${If} ${Errors}
        Return
    ${EndIf}
    FileOpen $1 "$LinkName" r
    ${If} ${Errors}
        FileClose $0
        Return
    ${EndIf}
    FileSeek $0 0 END $2
    FileSeek $1 0 END $3
    ${If} $2 == $3
    ${AndIf} $2 > 0
    ${AndIf} $2 <= 65536
        FileSeek $0 0 SET
        FileSeek $1 0 SET
        ${DoWhile} $2 > 0
            FileReadByte $0 $3
            FileReadByte $1 $4
            ${If} ${Errors}
            ${OrIf} $3 != $4
                ${ExitDo}
            ${EndIf}
            IntOp $2 $2 - 1
        ${Loop}
        ${If} $2 == 0
            StrCpy $Same 1
        ${EndIf}
    ${EndIf}
    FileClose $1
    FileClose $0
    ${If} $Same == 1
        Delete "$LinkName"
    ${EndIf}
FunctionEnd

Section "Uninstall"
    Call un.CheckRoot
    ${If} $Previous != 1
        !insertmacro StopSetup 16 "Установка AyuRust не найдена."
    ${EndIf}
    SetOutPath "$TEMP"
    StrCpy $LinkName "${LINK}"
    StrCpy $LinkCopy "$INSTDIR\menu.link"
    Call un.RemoveLink
    StrCpy $LinkName "${DEMOLINK}"
    StrCpy $LinkCopy "$INSTDIR\demo.link"
    Call un.RemoveLink
    StrCpy $LinkName "${SHORTCUT}"
    StrCpy $LinkCopy "$INSTDIR\desktop.link"
    Call un.RemoveLink
    RMDir "${MENU}"
    !insertmacro RemovePayload "$INSTDIR"
    RMDir "${HOME}"
    DeleteRegKey HKCU "${REGKEY}"
SectionEnd
