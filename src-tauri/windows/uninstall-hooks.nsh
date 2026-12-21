; Hooks of NOVA's installer (tauri.conf.json, bundle.windows.nsis.installerHooks).
;
; Before NOVA is removed, Windows gets back what NOVA changed about it: the taskbar's settings,
; the icons on the desktop, folders, the arrow on shortcuts. NOVA knows how
; (src/windows_look/uninstall.rs) and returns 0 when everything is back, 3 when it only can't
; find a few shortcuts any more (most likely deleted), anything else when something stayed changed.

!macro NSIS_HOOK_PREUNINSTALL
  ; An update takes NOVA away only for a moment: everything stays as it is.
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ; NOVA first: while it runs, it would dress new icons again.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    DetailPrint "Windows bekommt sein Aussehen zur${U+00FC}ck ..."
    StrCpy $1 ""
    ${If} ${Silent}
    ${OrIf} $PassiveMode = 1
      StrCpy $1 " --quiet"
    ${EndIf}
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --restore-windows$1' $0
    ${If} ${Errors}
      StrCpy $0 2
    ${EndIf}
    ${If} $0 = 3
      ; Their pictures only matter if NOVA's data is to go, and that is the person's choice.
      ${If} $DeleteAppDataCheckboxState = 1
        ${If} ${Silent}
        ${OrIf} $PassiveMode = 1
          StrCpy $DeleteAppDataCheckboxState 0
        ${Else}
          MessageBox MB_YESNO|MB_ICONQUESTION "Windows sieht wieder aus wie vorher.$\n$\nEin paar Verkn${U+00FC}pfungen mit NOVA-Icon findet NOVA nicht mehr. Meistens sind sie einfach gel${U+00F6}scht. Liegen sie auf einem USB-Stick oder einem anderen PC, verlieren sie ihr Bild, sobald NOVAs Daten weg sind.$\n$\nNOVAs Daten trotzdem l${U+00F6}schen?" IDYES nova_data_goes
          StrCpy $DeleteAppDataCheckboxState 0
          nova_data_goes:
        ${EndIf}
      ${EndIf}
    ${ElseIf} $0 <> 0
      ; Icons that are still tiles need their pictures, and the originals lie there too.
      StrCpy $DeleteAppDataCheckboxState 0
      ${IfNot} ${Silent}
      ${AndIf} $PassiveMode <> 1
        MessageBox MB_OK|MB_ICONINFORMATION "Nicht alles an Windows lie${U+00DF} sich zur${U+00FC}ckstellen. NOVAs Bilder und die Originale bleiben deshalb auf deinem PC, damit kein Icon kaputtgeht.$\n$\nWenn du NOVA wieder installierst, geht es unter Gestalten > Desktop > Alles zur${U+00FC}ck auf Original."
      ${EndIf}
    ${EndIf}
    ClearErrors
  ${EndIf}
!macroend
