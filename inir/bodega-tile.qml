// Bodega — tile do iNiR (quick settings) + atalho da loja
// O iNiR carrega este arquivo de /usr/share/inir/modules/bodega/.
// É o MESMO interruptor da loja: os dois falam com o bodegad
// via D-Bus, não são dois estados separados.
import QtQuick

// Esqueleto — a API exata de tiles depende da versão do iNiR.
// Contrato que a Bodega espera do iNiR:
//   - pasta de módulos escaneada na inicialização / reload
//   - registro de tile no quick settings
//   - provedor de busca no launcher
//   - notificações com progresso
Rectangle {
    width: 160; height: 72; radius: 12; color: "#222226"
    property bool aurEnabled: false // vem do bodegad: AurEnabledChanged
    Text { anchors.centerIn: parent; color: "white"; text: aurEnabled ? "AUR · Ligado" : "AUR · Desligado" }
    // Toque: se desligado, abre a confirmação da loja;
    // se ligado, chama DisableAUR() direto.
}
