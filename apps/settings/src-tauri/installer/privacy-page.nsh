!ifndef CAMDOK_PRIVACY_PAGE_INCLUDED
!define CAMDOK_PRIVACY_PAGE_INCLUDED
!include nsDialogs.nsh

Var CamdokPrivacyCheckbox

LangString CamdokPrivacyTitle 1033 "Privacy"
LangString CamdokPrivacyTitle 1034 "Privacidad"
LangString CamdokPrivacyTitle 1036 "Confidentialité"
LangString CamdokPrivacyTitle 1055 "Gizlilik"
LangString CamdokPrivacySubtitle 1033 "Optional connections and your preferences"
LangString CamdokPrivacySubtitle 1034 "Conexiones opcionales y tus preferencias"
LangString CamdokPrivacySubtitle 1036 "Connexions facultatives et préférences"
LangString CamdokPrivacySubtitle 1055 "İsteğe bağlı bağlantılar ve tercihlerin"
LangString CamdokPrivacyBody 1033 "Camdok has no analytics or telemetry. Updates contact GitHub. AI usage reads client credentials locally and authenticates only with its provider.$\r$\n$\r$\nWeather is enabled by default and needs a city or Windows location permission. Approximate coordinates go to Open-Meteo, or MET Norway as a backup; city lookup may use BigDataCloud. Selected wallpapers download from GitHub. These services see your IP.$\r$\n$\r$\nPreferences and caches stay on your PC. Optional connections can be disabled in Settings. Updates preserve existing choices."
LangString CamdokPrivacyBody 1034 "Camdok no tiene analítica ni telemetría. Las actualizaciones consultan GitHub. El uso de IA lee credenciales locales y se autentica solo con su proveedor.$\r$\n$\r$\nEl clima está activo por defecto y necesita una ciudad o permiso de ubicación de Windows. Envía coordenadas aproximadas a Open-Meteo, o MET Norway como respaldo; buscar la ciudad puede usar BigDataCloud. Los fondos elegidos se descargan de GitHub. Estos servicios reciben tu IP.$\r$\n$\r$\nAjustes y cachés quedan en tu PC. Puedes desactivar estas conexiones en Ajustes. Las actualizaciones conservan tus preferencias."
LangString CamdokPrivacyBody 1036 "Camdok n'a ni analyse ni télémétrie. Les mises à jour consultent GitHub. L'usage IA lit les identifiants locaux et s'authentifie uniquement auprès du fournisseur concerné.$\r$\n$\r$\nLa météo est activée par défaut et nécessite une ville ou l'autorisation de localisation Windows. Les coordonnées approximatives vont à Open-Meteo, ou MET Norway en secours ; la ville peut être recherchée via BigDataCloud. Les fonds choisis viennent de GitHub. Ces services voient votre IP.$\r$\n$\r$\nRéglages et caches restent sur votre PC. Ces connexions se désactivent dans Paramètres. Les choix existants sont conservés."
LangString CamdokPrivacyBody 1055 "Camdok kullanım verisi toplamaz ve göndermez. Yapay zekâ kullanımı, oturum bilgisini bilgisayarında okur ve yalnızca kendi sağlayıcısına bağlanır.$\r$\n$\r$\nHava durumu açık gelir; bir şehir ya da Windows konum izni ister. Yaklaşık konum Open-Meteo'ya, yedek olarak MET Norway'e gider; şehir araması BigDataCloud'u kullanabilir. Seçtiğin duvar kâğıtları GitHub'dan iner. Bu hizmetler IP adresini görür.$\r$\n$\r$\nTercihler ve önbellek bilgisayarında kalır. Bu bağlantıları Ayarlar'dan kapatabilirsin."
LangString CamdokPrivacyLink 1033 "Full privacy policy and service policies"
LangString CamdokPrivacyLink 1034 "Política completa y políticas de los servicios"
LangString CamdokPrivacyLink 1036 "Politique complète et politiques des services"
LangString CamdokPrivacyLink 1055 "Gizlilik ayrıntıları"
LangString CamdokPrivacyOfflineLabel 1033 "Disable update checks, AI usage and weather on first launch"
LangString CamdokPrivacyOfflineLabel 1034 "Desactivar consultas de actualizaciones, uso de IA y clima al iniciar"
LangString CamdokPrivacyOfflineLabel 1036 "Désactiver les recherches de mises à jour, l'usage IA et la météo au démarrage"
LangString CamdokPrivacyOfflineLabel 1055 "İlk açılışta yapay zekâ kullanımını ve hava durumunu kapat"
LangString CamdokPrivacyExisting 1033 "An existing configuration was found. Change these choices in Settings."
LangString CamdokPrivacyExisting 1034 "Ya existe una configuración. Cambia estas opciones desde Ajustes."
LangString CamdokPrivacyExisting 1036 "Une configuration existe déjà. Modifiez ces choix dans Paramètres."
LangString CamdokPrivacyExisting 1055 "Önceki ayarların bulundu. Bu seçimleri Ayarlar'dan değiştirebilirsin."

Function CamdokPrivacyPage
  IfSilent 0 +2
    Abort
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(CamdokPrivacyTitle)" "$(CamdokPrivacySubtitle)"
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 58% "$(CamdokPrivacyBody)"
  Pop $R0
  ${NSD_CreateLink} 0 62% 100% 8% "$(CamdokPrivacyLink)"
  Pop $R0
  ${NSD_OnClick} $R0 CamdokOpenPrivacyPolicy
  ${NSD_CreateCheckbox} 0 74% 100% 12% "$(CamdokPrivacyOfflineLabel)"
  Pop $CamdokPrivacyCheckbox
  ${If} ${FileExists} "$APPDATA\Camdok\config.json"
    EnableWindow $CamdokPrivacyCheckbox 0
    ${NSD_CreateLabel} 0 87% 100% 12% "$(CamdokPrivacyExisting)"
    Pop $R0
  ${ElseIf} $CamdokPrivacyOffline = 1
    ${NSD_SetState} $CamdokPrivacyCheckbox ${BST_CHECKED}
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function CamdokPrivacyLeave
  ${NSD_GetState} $CamdokPrivacyCheckbox $CamdokPrivacyOffline
FunctionEnd

Function CamdokOpenPrivacyPolicy
  Pop $R0
  ExecShell "open" "https://github.com/nocternuss/camdok/blob/main/PRIVACY.md"
FunctionEnd
!endif
