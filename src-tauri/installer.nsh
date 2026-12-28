; До версии 0.5 приложение ставилось в папку пользователя, где его могла подменить любая
; программа. Убираем ту копию: записи и настройки лежат отдельно, удаление их не трогает.
!macro NSIS_HOOK_PREINSTALL
  Push $R0
  Push $R1
  ReadRegStr $R0 HKCU "${UNINSTKEY}" "UninstallString"
  ${If} $R0 != ""
    StrCpy $R0 $R0 -1 1 ; без кавычек
    ${GetParent} $R0 $R1
    ${If} ${FileExists} "$R0"
      ; С _?= деинсталлятор работает на месте, и его можно дождаться
      ExecWait '"$R0" /S _?=$R1'
      Delete "$R0"
      RMDir "$R1"
    ${EndIf}
    ; При обновлении ярлыки не создаются заново, а старые только что удалены
    StrCpy $UpdateMode 0
  ${EndIf}
  Pop $R1
  Pop $R0
!macroend
