// Bodega — janela principal (QML / Quickshell, mesma cara do iNiR)
// Esqueleto: banner do AUR, confirmação de riscos, resultados.
// O estado real vem do bodegad via D-Bus; aqui só o desenho.
import QtQuick
import QtQuick.Controls

Rectangle {
    width: 720; height: 520
    color: "#1a1a1e"

    Column {
        anchors.fill: parent; anchors.margins: 16; spacing: 12

        Text { text: "Bodega"; color: "white"; font.pixelSize: 22; font.bold: true }
        TextField { width: parent.width; placeholderText: "Buscar apps…  ex: obs, spotify, vscode" }

        // Banner do AUR — estado inicial: desligado
        Rectangle {
            width: parent.width; height: 64; radius: 12; color: "#2a2416"
            Row {
                anchors.fill: parent; anchors.margins: 12; spacing: 12
                Column {
                    Text { text: "AUR desativado"; color: "white"; font.bold: true }
                    Text { text: "Só repositórios oficiais estão ativos."; color: "#aaa" }
                }
                Button { text: "Ativar AUR"; onClicked: confirmDialog.open() }
            }
        }

        // TODO: ligar o botão ao D-Bus EnableAUR() do bodegad,
        // depois de confirmar os riscos. Desligar é DisableAUR().

        Dialog {
            id: confirmDialog; title: "Ativar o AUR?"
            standardButtons: Dialog.Ok | Dialog.Cancel
            Text {
                text: "O AUR é feito pela comunidade, não é oficial.\nPacotes precisam compilar e podem quebrar.\nVocê sempre vai ver o PKGBUILD antes de instalar."
            }
        }

        Text { text: "RESULTADOS"; color: "#888"; font.pixelSize: 12 }
        // TODO: lista de apps — oficial sempre; AUR só se aur_enabled,
        // com etiqueta AUR. Instalados do AUR com a fonte desligada
        // aparecem como "sem atualização".
    }
}
