; Установщик работает с правами администратора, а в HKCU и в папку пользователя пишет любая
; программа. Поэтому отсюда нельзя ничего запускать или удалять по путям из HKCU.
; Копию, которая до версии 0.5 стояла в папке пользователя, убирает само приложение.
!macro NSIS_HOOK_PREINSTALL
  Push $R0
  ReadRegStr $R0 HKCU "${UNINSTKEY}" "UninstallString"
  ${If} $R0 != ""
    ; При обновлении ярлыки не создаются, а прежние вели в папку пользователя
    StrCpy $UpdateMode 0
  ${EndIf}
  Pop $R0
!macroend

; Сюда приложение кладёт проверенный установщик, см. updates.rs
!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\update\setup.exe"
  RMDir "$INSTDIR\update"
!macroend
