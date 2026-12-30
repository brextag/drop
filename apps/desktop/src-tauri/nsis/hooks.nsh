; Drop Windows NSIS installer hooks
; Registers "Share with Drop" right-click context menu for files, folders, and folder backgrounds
; using HKCU (no administrator elevation required for per-user installation).

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\*\shell\ShareWithDrop" "" "Share with Drop"
  WriteRegStr HKCU "Software\Classes\*\shell\ShareWithDrop" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\Classes\*\shell\ShareWithDrop\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --share "%1"'

  WriteRegStr HKCU "Software\Classes\Directory\shell\ShareWithDrop" "" "Share with Drop"
  WriteRegStr HKCU "Software\Classes\Directory\shell\ShareWithDrop" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\shell\ShareWithDrop\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --share "%1"'

  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\ShareWithDrop" "" "Share folder with Drop"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\ShareWithDrop" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\ShareWithDrop\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --share "%V"'

  ; Also create a SendTo shortcut so multi-selected items work smoothly via "Send to -> Drop"
  CreateShortCut "$APPDATA\Microsoft\Windows\SendTo\Drop.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "--share" "$INSTDIR\${MAINBINARYNAME}.exe" 0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Classes\*\shell\ShareWithDrop"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\ShareWithDrop"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\ShareWithDrop"
  Delete "$APPDATA\Microsoft\Windows\SendTo\Drop.lnk"
!macroend
