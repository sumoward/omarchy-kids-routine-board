import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Helpers.js" as Helpers

Panel {
    id: root
    moduleName: "io.github.sumoward.kids-routine-board"
    manageIpc: false

    property var anchorItem: null
    property var hostWidget: null
    property string backendCommand:
        String(Qt.resolvedUrl("bin/omarchy-kids-routines")).replace(/^file:\/\//, "")

    property var snapshot: null
    property string selectedRoutineId: ""
    property string activeTab: "checklist" // "checklist" | "stars" | "parent"
    property string statusBanner: ""
    property string errorBanner: ""

    // Active countdown timer state (only runs Timer while timerRunning is true)
    property string timerChildId: ""
    property string timerStepId: ""
    property string timerRoutineId: ""
    property int timerTotalSecs: 0
    property int timerRemainingSecs: 0
    property bool timerRunning: false

    property int requestCounter: 0

    readonly property var activeChild: root.snapshot && root.snapshot.activeChild
        ? root.snapshot.activeChild
        : null
    readonly property var childRoutines: root.activeChild && root.activeChild.routines
        ? root.activeChild.routines
        : []
    readonly property var currentRoutine: findRoutine(root.selectedRoutineId)
    readonly property bool pinConfigured: root.snapshot ? root.snapshot.pinConfigured === true : false
    readonly property bool parentUnlocked: root.snapshot ? root.snapshot.parentUnlocked === true : false
    readonly property color fgColor: root.barForeground
    readonly property color accentColor: root.activeChild && root.activeChild.accentColor
        ? root.activeChild.accentColor
        : "#f59e0b"

    function open() {
        root.controller.show()
        ensureDaemonAndRefresh()
    }

    function close() {
        root.controller.hide()
    }

    function switchPanel(direction) {
        if (root.bar && typeof root.bar.switchPanelFrom === "function") {
            return root.bar.switchPanelFrom(root.hostWidget || root, direction)
        }
        return false
    }

    function findRoutine(routineId) {
        if (!root.childRoutines || root.childRoutines.length === 0) return null
        for (var i = 0; i < root.childRoutines.length; i++) {
            if (root.childRoutines[i].id === routineId) return root.childRoutines[i]
        }
        return root.childRoutines[0]
    }

    function isStepDone(routineObj, stepId) {
        if (!routineObj || !routineObj.completedStepIds) return false
        return routineObj.completedStepIds.indexOf(stepId) !== -1
    }

    function ensureDaemonAndRefresh() {
        if (!daemonProcess.running) {
            daemonProcess.running = true
        }
        sendRequest({ action: "get_snapshot" })
    }

    function sendRequest(payload) {
        root.errorBanner = ""
        if (!daemonProcess.running) {
            daemonProcess.running = true
        }
        root.requestCounter += 1
        payload.id = "req-" + root.requestCounter
        try {
            daemonProcess.write(JSON.stringify(payload) + "\n")
        } catch (e) {
            root.errorBanner = strings.t("plugin.unavailable")
        }
    }

    function applySnapshot(nextSnap) {
        if (!nextSnap) return
        root.snapshot = nextSnap

        if (root.hostWidget && typeof root.hostWidget.applyBarSummary === "function" && nextSnap.barSummary) {
            root.hostWidget.applyBarSummary(nextSnap.barSummary)
        }

        var child = nextSnap.activeChild
        if (child && child.routines && child.routines.length > 0) {
            var keepExisting = false
            for (var i = 0; i < child.routines.length; i++) {
                if (child.routines[i].id === root.selectedRoutineId) {
                    keepExisting = true
                    break
                }
            }
            if (!keepExisting) {
                var scheduledId = child.schedule && child.schedule.activeRoutineId
                    ? child.schedule.activeRoutineId
                    : child.routines[0].id
                root.selectedRoutineId = scheduledId
            }
        }
    }

    function startOrToggleTimer(routineId, step) {
        if (!step || !step.durationSecs || step.durationSecs <= 0) return
        var childId = root.activeChild ? root.activeChild.id : ""
        if (root.timerChildId === childId && root.timerStepId === step.id && root.timerRoutineId === routineId) {
            root.timerRunning = !root.timerRunning
            return
        }
        root.timerChildId = childId
        root.timerRoutineId = routineId
        root.timerStepId = step.id
        root.timerTotalSecs = step.durationSecs
        root.timerRemainingSecs = step.durationSecs
        root.timerRunning = true
    }

    function resetTimer() {
        root.timerRunning = false
        root.timerRemainingSecs = root.timerTotalSecs
    }

    Commons.Translations {
        id: strings
        directory: Qt.resolvedUrl("i18n")
    }

    Timer {
        id: countdownTimer
        interval: 1000
        repeat: true
        running: root.timerRunning && root.timerRemainingSecs > 0
        onTriggered: {
            if (root.timerRemainingSecs > 1) {
                root.timerRemainingSecs -= 1
            } else {
                root.timerRemainingSecs = 0
                root.timerRunning = false
                if (root.timerRoutineId && root.timerStepId) {
                    var req = {
                        action: "toggle_step",
                        routineId: root.timerRoutineId,
                        stepId: root.timerStepId,
                        completed: true
                    }
                    if (root.timerChildId) req.childId = root.timerChildId
                    root.sendRequest(req)
                }
            }
        }
    }

    Process {
        id: daemonProcess
        command: [root.backendCommand, "daemon"]
        running: false
        stdinEnabled: true

        stdout: SplitParser {
            onRead: function(line) {
                var trimmed = String(line || "").trim()
                if (!trimmed) return
                try {
                    var resp = JSON.parse(trimmed)
                    if (!resp) return
                    if (!resp.ok) {
                        root.errorBanner = resp.error && resp.error.message
                            ? resp.error.message
                            : "Request failed"
                        return
                    }
                    var data = resp.data
                    if (!data) return
                    if (data.snapshot) {
                        root.applySnapshot(data.snapshot)
                        if (data.outcome && data.outcome.routineCompletedNow) {
                            root.statusBanner = strings.t("checklist.completeBanner")
                        }
                    } else if (data.children !== undefined) {
                        root.applySnapshot(data)
                    }
                } catch (e) {
                    root.errorBanner = "Invalid response from backend"
                }
            }
        }
    }

    KeyboardPanel {
        id: panel
        anchorItem: root.anchorItem
        owner: root.hostWidget || root
        bar: root.bar
        open: root.opened
        focusTarget: keyCatcher
        contentWidth: panel.fittedContentWidth(Style.space(440))
        contentHeight: panel.fittedContentHeight(Math.min(contentColumn.implicitHeight, Style.space(580)))

        PanelKeyCatcher {
            id: keyCatcher
            anchors.fill: parent
            onCloseRequested: root.close()
            onTabRequested: function(direction) { root.switchPanel(direction) }

            Column {
                id: contentColumn
                width: parent.width
                spacing: Style.space(10)

                // Header: Title, Child Switcher, Streak & Star Pill
                RowLayout {
                    width: parent.width
                    spacing: Style.space(8)

                    PlainText {
                        text: strings.t("plugin.title")
                        color: Commons.Color.popups.text
                        font.family: Style.font.family
                        font.pixelSize: Style.font.subtitle
                        font.bold: true
                        Layout.fillWidth: true
                    }

                    // Streak & Star summary chip
                    Rectangle {
                        visible: root.activeChild !== null
                        radius: Style.space(10)
                        color: Qt.rgba(1, 1, 1, 0.08)
                        implicitWidth: summaryChipRow.implicitWidth + Style.space(14)
                        implicitHeight: Style.space(26)

                        Row {
                            id: summaryChipRow
                            anchors.centerIn: parent
                            spacing: Style.space(8)

                            PlainText {
                                text: "🔥 " + (root.activeChild ? root.activeChild.streaks.currentStreak : 0) + "d"
                                color: Commons.Color.popups.text
                                font.family: Style.font.family
                                font.pixelSize: Style.font.caption
                                font.bold: true
                            }

                            PlainText {
                                text: "★ " + (root.activeChild ? root.activeChild.starBalance : 0)
                                color: root.accentColor
                                font.family: Style.font.family
                                font.pixelSize: Style.font.caption
                                font.bold: true
                            }
                        }
                    }
                }

                // Multi-child profile selector row
                Flow {
                    width: parent.width
                    spacing: Style.space(6)
                    visible: root.snapshot && root.snapshot.children && root.snapshot.children.length > 0

                    Repeater {
                        model: root.snapshot ? root.snapshot.children : []
                        delegate: Rectangle {
                            required property var modelData
                            readonly property bool selected: root.activeChild && root.activeChild.id === modelData.id

                            radius: Style.space(14)
                            color: selected ? Qt.rgba(0.96, 0.62, 0.04, 0.24) : Qt.rgba(1, 1, 1, 0.06)
                            border.width: selected ? 1 : 0
                            border.color: root.accentColor
                            implicitWidth: childPillRow.implicitWidth + Style.space(16)
                            implicitHeight: Style.space(28)

                            Row {
                                id: childPillRow
                                anchors.centerIn: parent
                                spacing: Style.space(6)

                                PlainText {
                                    text: modelData.avatar || "⭐"
                                    font.pixelSize: Style.font.body
                                }
                                PlainText {
                                    text: modelData.name || ""
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                    font.bold: selected
                                }
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    root.statusBanner = ""
                                    root.sendRequest({ action: "select_child", childId: modelData.id })
                                }
                            }
                        }
                    }
                }

                // Main Mode Tabs: Checklist | Star Jar | Parent
                RowLayout {
                    width: parent.width
                    spacing: Style.space(6)

                    Repeater {
                        model: [
                            { key: "checklist", label: strings.t("tab.checklist"), icon: "✓" },
                            { key: "stars", label: strings.t("tab.stars"), icon: "★" },
                            { key: "parent", label: strings.t("tab.parent"), icon: root.parentUnlocked ? "🔓" : "🔒" }
                        ]
                        delegate: Rectangle {
                            required property var modelData
                            readonly property bool selected: root.activeTab === modelData.key

                            Layout.fillWidth: true
                            implicitHeight: Style.space(32)
                            radius: Style.space(8)
                            color: selected ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.05)

                            PlainText {
                                anchors.centerIn: parent
                                text: modelData.icon + " " + modelData.label
                                color: Commons.Color.popups.text
                                font.family: Style.font.family
                                font.pixelSize: Style.font.caption
                                font.bold: selected
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    root.activeTab = modelData.key
                                    root.errorBanner = ""
                                }
                            }
                        }
                    }
                }

                // Error banner
                Rectangle {
                    visible: root.errorBanner.length > 0
                    width: parent.width
                    implicitHeight: errText.implicitHeight + Style.space(12)
                    radius: Style.space(8)
                    color: Qt.rgba(0.9, 0.25, 0.25, 0.22)

                    PlainText {
                        id: errText
                        anchors.fill: parent
                        anchors.margins: Style.space(6)
                        text: root.errorBanner
                        color: Commons.Color.popups.text
                        font.family: Style.font.family
                        font.pixelSize: Style.font.caption
                        wrapMode: Text.WordWrap
                    }
                }

                // ===================== TAB 1: CHECKLIST =====================
                Column {
                    visible: root.activeTab === "checklist"
                    width: parent.width
                    spacing: Style.space(8)

                    // Routine tabs
                    Flow {
                        width: parent.width
                        spacing: Style.space(6)

                        Repeater {
                            model: root.childRoutines
                            delegate: Rectangle {
                                required property var modelData
                                readonly property bool selected: root.currentRoutine && root.currentRoutine.id === modelData.id
                                readonly property bool isComplete: modelData.progress && modelData.progress.isComplete === true

                                radius: Style.space(8)
                                color: selected ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.05)
                                border.width: selected ? 1 : 0
                                border.color: isComplete ? "#22c55e" : root.accentColor
                                implicitWidth: routineTabRow.implicitWidth + Style.space(14)
                                implicitHeight: Style.space(30)

                                Row {
                                    id: routineTabRow
                                    anchors.centerIn: parent
                                    spacing: Style.space(5)

                                    PlainText {
                                        text: modelData.icon || "📋"
                                        font.pixelSize: Style.font.caption
                                    }
                                    PlainText {
                                        text: modelData.name || ""
                                        color: Commons.Color.popups.text
                                        font.family: Style.font.family
                                        font.pixelSize: Style.font.caption
                                        font.bold: selected
                                    }
                                    PlainText {
                                        text: modelData.progress
                                            ? (modelData.progress.completedCount + "/" + modelData.progress.totalCount)
                                            : ""
                                        color: isComplete ? "#22c55e" : root.accentColor
                                        font.family: Style.font.family
                                        font.pixelSize: Style.font.caption
                                    }
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        root.selectedRoutineId = modelData.id
                                        root.statusBanner = ""
                                    }
                                }
                            }
                        }
                    }

                    // Celebratory completion banner
                    Rectangle {
                        id: celebrationBanner
                        readonly property bool showBanner: root.currentRoutine
                            && root.currentRoutine.progress
                            && root.currentRoutine.progress.isComplete === true
                        visible: showBanner
                        width: parent.width
                        implicitHeight: Style.space(38)
                        radius: Style.space(10)
                        color: Qt.rgba(0.13, 0.77, 0.37, 0.24)
                        opacity: showBanner ? 1 : 0
                        scale: showBanner ? 1 : 0.96

                        Behavior on opacity {
                            NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic }
                        }
                        Behavior on scale {
                            NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic }
                        }

                        PlainText {
                            anchors.centerIn: parent
                            text: "🎉 " + strings.t("checklist.completeBanner") + " (+" + (root.currentRoutine ? root.currentRoutine.completionBonusStars : 0) + " ★)"
                            color: Commons.Color.popups.text
                            font.family: Style.font.family
                            font.pixelSize: Style.font.body
                            font.bold: true
                        }
                    }

                    // Kid-friendly visual step cards
                    Column {
                        width: parent.width
                        spacing: Style.space(6)

                        Repeater {
                            model: root.currentRoutine ? root.currentRoutine.steps : []
                            delegate: Rectangle {
                                required property var modelData
                                readonly property bool done: root.isStepDone(root.currentRoutine, modelData.id)
                                readonly property bool hasTimer: modelData.durationSecs && modelData.durationSecs > 0
                                readonly property bool isTimerTarget: root.timerStepId === modelData.id
                                    && root.currentRoutine
                                    && root.timerRoutineId === root.currentRoutine.id
                                    && root.activeChild
                                    && root.timerChildId === root.activeChild.id

                                width: parent.width
                                implicitHeight: Style.space(64)
                                radius: Style.space(12)
                                color: done
                                    ? Qt.rgba(0.13, 0.77, 0.37, 0.18)
                                    : Qt.rgba(1, 1, 1, 0.07)
                                border.width: 1
                                border.color: done
                                    ? Qt.rgba(0.13, 0.77, 0.37, 0.55)
                                    : Qt.rgba(1, 1, 1, 0.12)

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: Style.space(10)
                                    spacing: Style.space(10)

                                    // Big completion circle
                                    Rectangle {
                                        implicitWidth: Style.space(34)
                                        implicitHeight: Style.space(34)
                                        radius: Style.space(17)
                                        color: done ? "#22c55e" : Qt.rgba(1, 1, 1, 0.1)

                                        PlainText {
                                            anchors.centerIn: parent
                                            text: done ? "✓" : (modelData.icon || "⭐")
                                            color: "#ffffff"
                                            font.pixelSize: Style.font.subtitle
                                            font.bold: true
                                        }

                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: {
                                                var req = {
                                                    action: "toggle_step",
                                                    routineId: root.currentRoutine.id,
                                                    stepId: modelData.id,
                                                    completed: !done
                                                }
                                                if (root.activeChild && root.activeChild.id) req.childId = root.activeChild.id
                                                root.sendRequest(req)
                                            }
                                        }
                                    }

                                    // Step title & star reward
                                    Column {
                                        Layout.fillWidth: true
                                        spacing: Style.space(2)

                                        PlainText {
                                            width: parent.width
                                            text: modelData.label || ""
                                            color: Commons.Color.popups.text
                                            font.family: Style.font.family
                                            font.pixelSize: Style.font.body
                                            font.bold: !done
                                            font.strikeout: done
                                            elide: Text.ElideRight
                                        }

                                        PlainText {
                                            text: "+" + (modelData.stars || 1) + " ★"
                                                + (hasTimer ? ("  ·  " + Helpers.formatDuration(modelData.durationSecs)) : "")
                                            color: root.accentColor
                                            font.family: Style.font.family
                                            font.pixelSize: Style.font.caption
                                        }

                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: {
                                                var req = {
                                                    action: "toggle_step",
                                                    routineId: root.currentRoutine.id,
                                                    stepId: modelData.id,
                                                    completed: !done
                                                }
                                                if (root.activeChild && root.activeChild.id) req.childId = root.activeChild.id
                                                root.sendRequest(req)
                                            }
                                        }
                                    }

                                    // Optional visual countdown ring button
                                    CountdownRing {
                                        visible: hasTimer
                                        totalSeconds: modelData.durationSecs || 60
                                        remainingSeconds: isTimerTarget
                                            ? root.timerRemainingSecs
                                            : (modelData.durationSecs || 60)
                                        running: isTimerTarget && root.timerRunning
                                        ringColor: done ? "#22c55e" : root.accentColor
                                        textColor: Commons.Color.popups.text

                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: root.startOrToggleTimer(root.currentRoutine.id, modelData)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // ===================== TAB 2: STAR JAR =====================
                Column {
                    visible: root.activeTab === "stars"
                    width: parent.width
                    spacing: Style.space(10)

                    // Big Star Jar & Streak summary card
                    Rectangle {
                        width: parent.width
                        implicitHeight: Style.space(72)
                        radius: Style.space(12)
                        color: Qt.rgba(0.96, 0.62, 0.04, 0.16)

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: Style.space(12)
                            spacing: Style.space(12)

                            Column {
                                Layout.fillWidth: true
                                PlainText {
                                    text: "★ " + (root.activeChild ? root.activeChild.starBalance : 0)
                                    color: root.accentColor
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.title
                                    font.bold: true
                                }
                                PlainText {
                                    text: strings.t("stars.balance")
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                }
                            }

                            Column {
                                PlainText {
                                    text: "🔥 " + (root.activeChild ? root.activeChild.streaks.currentStreak : 0) + "d"
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.subtitle
                                    font.bold: true
                                }
                                PlainText {
                                    text: strings.t("stars.best") + ": " + (root.activeChild ? root.activeChild.streaks.bestStreak : 0) + "d"
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                }
                            }
                        }
                    }

                    PlainText {
                        text: strings.t("stars.rewards")
                        color: Commons.Color.popups.text
                        font.family: Style.font.family
                        font.pixelSize: Style.font.caption
                        font.bold: true
                    }

                    Column {
                        width: parent.width
                        spacing: Style.space(6)

                        Repeater {
                            model: root.activeChild ? root.activeChild.rewards : []
                            delegate: Rectangle {
                                required property var modelData
                                readonly property int balance: root.activeChild ? root.activeChild.starBalance : 0
                                readonly property bool canAfford: balance >= modelData.costStars

                                width: parent.width
                                implicitHeight: Style.space(48)
                                radius: Style.space(10)
                                color: Qt.rgba(1, 1, 1, 0.06)

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: Style.space(8)
                                    spacing: Style.space(8)

                                    PlainText {
                                        text: modelData.icon || "🎁"
                                        font.pixelSize: Style.font.subtitle
                                    }

                                    Column {
                                        Layout.fillWidth: true
                                        PlainText {
                                            text: modelData.title || ""
                                            color: Commons.Color.popups.text
                                            font.family: Style.font.family
                                            font.pixelSize: Style.font.body
                                            elide: Text.ElideRight
                                        }
                                        PlainText {
                                            text: modelData.costStars + " ★"
                                            color: root.accentColor
                                            font.family: Style.font.family
                                            font.pixelSize: Style.font.caption
                                        }
                                    }

                                    Rectangle {
                                        implicitWidth: redeemLabel.implicitWidth + Style.space(16)
                                        implicitHeight: Style.space(28)
                                        radius: Style.space(8)
                                        color: canAfford
                                            ? (root.parentUnlocked ? "#22c55e" : Qt.rgba(1, 1, 1, 0.14))
                                            : Qt.rgba(1, 1, 1, 0.06)

                                        PlainText {
                                            id: redeemLabel
                                            anchors.centerIn: parent
                                            text: root.parentUnlocked
                                                ? strings.t("stars.redeem")
                                                : strings.t("stars.unlockToRedeem")
                                            color: Commons.Color.popups.text
                                            font.family: Style.font.family
                                            font.pixelSize: Style.font.caption
                                            font.bold: canAfford
                                        }

                                        MouseArea {
                                            anchors.fill: parent
                                            enabled: canAfford
                                            cursorShape: canAfford ? Qt.PointingHandCursor : Qt.ArrowCursor
                                            onClicked: {
                                                if (!root.parentUnlocked) {
                                                    root.activeTab = "parent"
                                                } else {
                                                    var req = {
                                                        action: "redeem_reward",
                                                        rewardId: modelData.id
                                                    }
                                                    if (root.activeChild && root.activeChild.id) req.childId = root.activeChild.id
                                                    root.sendRequest(req)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    PlainText {
                        visible: root.activeChild && root.activeChild.recentLedger && root.activeChild.recentLedger.length > 0
                        text: strings.t("stars.recent")
                        color: Commons.Color.popups.text
                        font.family: Style.font.family
                        font.pixelSize: Style.font.caption
                        font.bold: true
                    }

                    Column {
                        width: parent.width
                        spacing: Style.space(4)

                        Repeater {
                            model: root.activeChild && root.activeChild.recentLedger
                                ? root.activeChild.recentLedger.slice(0, 5)
                                : []
                            delegate: RowLayout {
                                required property var modelData
                                width: parent.width

                                PlainText {
                                    Layout.fillWidth: true
                                    text: modelData.note || ""
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                    elide: Text.ElideRight
                                }

                                PlainText {
                                    text: (modelData.delta > 0 ? "+" : "") + modelData.delta + " ★"
                                    color: modelData.delta >= 0 ? "#22c55e" : "#f87171"
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                    font.bold: true
                                }
                            }
                        }
                    }
                }

                // ===================== TAB 3: PARENT MODE =====================
                Column {
                    visible: root.activeTab === "parent"
                    width: parent.width
                    spacing: Style.space(10)

                    // Locked / Setup PIN gate
                    Column {
                        visible: !root.parentUnlocked
                        width: parent.width
                        spacing: Style.space(8)

                        PlainText {
                            text: root.pinConfigured
                                ? strings.t("parent.unlockTitle")
                                : strings.t("parent.setPinTitle")
                            color: Commons.Color.popups.text
                            font.family: Style.font.family
                            font.pixelSize: Style.font.subtitle
                            font.bold: true
                        }

                        Rectangle {
                            width: parent.width
                            implicitHeight: Style.space(36)
                            radius: Style.space(8)
                            color: Qt.rgba(1, 1, 1, 0.08)
                            border.width: 1
                            border.color: Qt.rgba(1, 1, 1, 0.16)

                            TextInput {
                                id: pinField
                                anchors.fill: parent
                                anchors.margins: Style.space(8)
                                color: Commons.Color.popups.text
                                font.family: Style.font.family
                                font.pixelSize: Style.font.body
                                echoMode: TextInput.Password
                                inputMethodHints: Qt.ImhDigitsOnly
                                maximumLength: 12
                                onAccepted: submitPin()
                            }

                            PlainText {
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.left: parent.left
                                anchors.leftMargin: Style.space(8)
                                visible: pinField.text.length === 0
                                text: strings.t("parent.pinHint")
                                color: Qt.rgba(1, 1, 1, 0.45)
                                font.family: Style.font.family
                                font.pixelSize: Style.font.caption
                            }
                        }

                        Rectangle {
                            width: parent.width
                            implicitHeight: Style.space(34)
                            radius: Style.space(8)
                            color: root.accentColor

                            PlainText {
                                anchors.centerIn: parent
                                text: root.pinConfigured
                                    ? strings.t("parent.unlock")
                                    : strings.t("parent.setPin")
                                color: "#111827"
                                font.family: Style.font.family
                                font.pixelSize: Style.font.body
                                font.bold: true
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: submitPin()
                            }
                        }
                    }

                    // Unlocked Parent Controls
                    Column {
                        visible: root.parentUnlocked
                        width: parent.width
                        spacing: Style.space(10)

                        RowLayout {
                            width: parent.width
                            PlainText {
                                Layout.fillWidth: true
                                text: strings.t("parent.adjustStars")
                                color: Commons.Color.popups.text
                                font.family: Style.font.family
                                font.pixelSize: Style.font.caption
                                font.bold: true
                            }

                            Rectangle {
                                implicitWidth: lockText.implicitWidth + Style.space(14)
                                implicitHeight: Style.space(26)
                                radius: Style.space(6)
                                color: Qt.rgba(1, 1, 1, 0.12)

                                PlainText {
                                    id: lockText
                                    anchors.centerIn: parent
                                    text: "🔒 " + strings.t("parent.lock")
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: root.sendRequest({ action: "lock_parent" })
                                }
                            }
                        }

                        RowLayout {
                            width: parent.width
                            spacing: Style.space(6)

                            Repeater {
                                model: [
                                    { label: "+1 ★", delta: 1, note: "Parent bonus (+1)" },
                                    { label: "+3 ★", delta: 3, note: "Parent bonus (+3)" },
                                    { label: "+5 ★", delta: 5, note: "Parent bonus (+5)" },
                                    { label: "-1 ★", delta: -1, note: "Parent adjustment (-1)" }
                                ]
                                delegate: Rectangle {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    implicitHeight: Style.space(32)
                                    radius: Style.space(8)
                                    color: Qt.rgba(1, 1, 1, 0.1)

                                    PlainText {
                                        anchors.centerIn: parent
                                        text: modelData.label
                                        color: Commons.Color.popups.text
                                        font.family: Style.font.family
                                        font.pixelSize: Style.font.caption
                                        font.bold: true
                                    }

                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            var req = {
                                                action: "adjust_stars",
                                                delta: modelData.delta,
                                                note: modelData.note
                                            }
                                            if (root.activeChild && root.activeChild.id) req.childId = root.activeChild.id
                                            root.sendRequest(req)
                                        }
                                    }
                                }
                            }
                        }

                        // Quick Add Child
                        PlainText {
                            text: strings.t("parent.addChild")
                            color: Commons.Color.popups.text
                            font.family: Style.font.family
                            font.pixelSize: Style.font.caption
                            font.bold: true
                        }

                        RowLayout {
                            width: parent.width
                            spacing: Style.space(6)

                            Rectangle {
                                Layout.fillWidth: true
                                implicitHeight: Style.space(32)
                                radius: Style.space(8)
                                color: Qt.rgba(1, 1, 1, 0.08)

                                TextInput {
                                    id: newChildNameField
                                    anchors.fill: parent
                                    anchors.margins: Style.space(6)
                                    color: Commons.Color.popups.text
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                    maximumLength: 40
                                }

                                PlainText {
                                    anchors.verticalCenter: parent.verticalCenter
                                    anchors.left: parent.left
                                    anchors.leftMargin: Style.space(6)
                                    visible: newChildNameField.text.length === 0
                                    text: "Child name"
                                    color: Qt.rgba(1, 1, 1, 0.45)
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                }
                            }

                            Rectangle {
                                implicitWidth: Style.space(64)
                                implicitHeight: Style.space(32)
                                radius: Style.space(8)
                                color: root.accentColor

                                PlainText {
                                    anchors.centerIn: parent
                                    text: "+ Add"
                                    color: "#111827"
                                    font.family: Style.font.family
                                    font.pixelSize: Style.font.caption
                                    font.bold: true
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        var nm = newChildNameField.text.trim()
                                        if (!nm) return
                                        root.sendRequest({ action: "add_child", name: nm, avatar: "🦖" })
                                        newChildNameField.text = ""
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    function submitPin() {
        var value = String(pinField.text || "").trim()
        pinField.text = ""
        if (!value) return
        if (root.pinConfigured) {
            root.sendRequest({ action: "unlock_parent", pin: value })
        } else {
            root.sendRequest({ action: "set_pin", pin: value })
        }
    }
}
