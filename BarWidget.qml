import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Helpers.js" as Helpers

BarWidget {
    id: root
    moduleName: "io.github.sumoward.kids-routine-board"

    readonly property string backendCommand:
        String(Qt.resolvedUrl("bin/omarchy-kids-routines")).replace(/^file:\/\//, "")

    readonly property bool opened: panelLoader.item
        ? panelLoader.item.opened === true
        : false
    readonly property bool popoutSwitchClosing: panelLoader.item
        ? panelLoader.item.popoutSwitchClosing === true
        : false

    readonly property bool showNextStep: root.settings && root.settings.showNextStep !== undefined
        ? Boolean(root.settings.showNextStep)
        : true
    readonly property bool autoReminderHighlight: root.settings && root.settings.autoReminderHighlight !== undefined
        ? Boolean(root.settings.autoReminderHighlight)
        : true

    property var summary: null
    property bool backendAvailable: true
    property bool refreshQueued: false

    implicitWidth: button.implicitWidth
    implicitHeight: button.implicitHeight

    function open() {
        if (panelLoader.item) panelLoader.item.open()
    }

    function close() {
        if (panelLoader.item) panelLoader.item.close()
    }

    function toggle() {
        if (panelLoader.item) panelLoader.item.toggle()
    }

    function closeForPopoutSwitch() {
        if (panelLoader.item) panelLoader.item.closeForPopoutSwitch()
    }

    function applyBarSummary(nextSummary) {
        if (!nextSummary) return
        root.summary = nextSummary
        root.backendAvailable = true
    }

    function requestSummaryRefresh() {
        if (summaryProcess.running) {
            root.refreshQueued = true
            return
        }
        root.refreshQueued = false
        summaryProcess.running = true
    }

    function injectPanel() {
        var target = panelLoader.item
        if (!target) return
        target.moduleName = root.moduleName
        target.bar = root.bar
        target.anchorItem = button
        target.hostWidget = root
        target.backendCommand = root.backendCommand
    }

    onBarChanged: injectPanel()

    Commons.Translations {
        id: strings
        directory: Qt.resolvedUrl("i18n")
    }

    SystemClock {
        id: minuteClock
        precision: SystemClock.Minutes
        onDateChanged: root.requestSummaryRefresh()
    }

    Process {
        id: summaryProcess
        command: [root.backendCommand, "bar-summary"]
        running: false

        stdout: SplitParser {
            onRead: function(line) {
                var trimmed = String(line || "").trim()
                if (!trimmed) return
                try {
                    var resp = JSON.parse(trimmed)
                    if (resp && resp.ok && resp.data) {
                        root.applyBarSummary(resp.data)
                    }
                } catch (e) {
                    // Ignore malformed lines
                }
            }
        }

        onExited: function(exitCode) {
            if (exitCode !== 0 && !root.summary) {
                root.backendAvailable = false
            }
            if (root.refreshQueued) {
                root.refreshQueued = false
                summaryProcess.running = true
            }
        }
    }

    Loader {
        id: panelLoader
        active: true
        source: Qt.resolvedUrl("Panel.qml")
        visible: false
        onLoaded: {
            root.injectPanel()
            Qt.callLater(root.injectPanel)
        }
    }

    WidgetButton {
        id: button
        anchors.fill: parent
        bar: root.bar
        active: root.autoReminderHighlight && root.summary && root.summary.reminderDue === true
        text: root.backendAvailable
            ? Helpers.barLabel(root.summary, root.showNextStep, root.vertical)
            : "★ !"
        tooltipText: root.backendAvailable
            ? Helpers.barTooltip(root.summary)
            : Helpers.neutralizeMarkup(strings.t("plugin.unavailable"))

        onPressed: function(buttonCode) {
            if (buttonCode === Qt.LeftButton) {
                root.toggle()
            } else if (buttonCode === Qt.RightButton) {
                root.requestSummaryRefresh()
            }
        }
    }

    Component.onCompleted: requestSummaryRefresh()
}
