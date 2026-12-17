import QtQuick
import QtQuick.Controls as QQC
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Model.js" as Model

// Tasks: a clipboard in the bar + a panel with Overdue, Today, Upcoming (and
// collapsible Stale and Done recently). All the logic lives in the `tasks`
// binary (list in ~/.config/tasks/tasks.json): the plugin reads `tasks json`
// and calls `tasks add|edit|toggle|snooze|rm ...`. Reminders on time come from
// the systemd service tasks.service, not from this plugin.
Panel {
  id: root
  moduleName: "odiegomadureira.tasks"
  ipcTarget: "odiegomadureira.tasks"
  manageIpc: false

  Commons.Translations { id: strings; directory: Qt.resolvedUrl("i18n") }
  readonly property var tr: ({ t: function(key) { return strings.t(key) }, tn: function(key, n) { return strings.tn(key, n) }, locale: Commons.I18n.formatLocale })

  readonly property string home: Quickshell.env("HOME")
  readonly property string cli: home + "/.local/bin/tasks"

  property var snap: null
  property bool loaded: false
  property bool noAgent: false
  property string actionError: ""
  property int cursor: -1
  property var queue: []
  property int editingId: 0
  property string tagFilter: ""
  property bool showStale: false
  property bool showDone: false
  // Rows that are sliding out (ids) and rows that just arrived somewhere else.
  property var leaving: ({})
  property var fresh: ({})
  property var pending: []

  readonly property var sec: Model.sections(snap, showStale, showDone, tagFilter)
  readonly property var items: sec.flat
  readonly property bool attention: Model.attention(snap)

  readonly property color foreground: bar ? bar.foreground : Commons.Color.foreground
  readonly property color urgent: bar ? bar.urgent : Commons.Color.urgent
  readonly property color dim: Qt.darker(foreground, 1.55)
  readonly property string fontFamily: bar ? bar.fontFamily : Style.font.family

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  onItemsChanged: if (cursor >= items.length) cursor = items.length - 1

  function read() {
    if (!reading.running) reading.running = true
  }

  // Actions run one at a time, and the list is read again after each.
  function run(args) {
    queue = queue.concat([[root.cli].concat(args)])
    next()
  }

  function next() {
    if (running.running || queue.length === 0) return
    running.command = queue[0]
    queue = queue.slice(1)
    running.running = true
  }

  // The row slides down and fades, then the action runs; the row shows up in
  // its new place sliding in from above.
  function act(id, args, keep) {
    var l = Object.assign({}, leaving)
    l[id] = true
    leaving = l
    var f = Object.assign({}, fresh)
    f[id] = true
    fresh = f
    pending = pending.concat([args])
    if (!delay.running) delay.start()
    freshReset.restart()
  }

  function submit() {
    var t = entry.text.trim()
    if (t === "") return
    if (editingId > 0) {
      run(["edit", String(editingId), "--quick", t])
      editingId = 0
    } else {
      run(["add", "--"].concat(t.split(/\s+/)))
    }
    entry.text = ""
  }

  function startEdit(it) {
    editingId = it.id
    entry.text = Model.quickText(it)
    entry.forceActiveFocus()
    entry.cursorPosition = entry.text.length
  }

  function cancelEdit() {
    editingId = 0
    entry.text = ""
  }

  function toggleTask(id) { act(id, ["toggle", String(id)]) }
  function remove(id) { act(id, ["rm", String(id)]) }
  function snooze(id, how) { act(id, ["snooze", String(id), how]) }

  function editFile() {
    if (!snap || !snap.file) return
    Quickshell.execDetached(["omarchy-launch-editor", snap.file])
    root.close()
  }

  function move(d) {
    var n = items.length
    if (n === 0) return
    cursor = cursor < 0 ? (d > 0 ? 0 : n - 1) : Math.max(0, Math.min(n - 1, cursor + d))
  }

  function summaryText() {
    if (!loaded) return strings.t("loading")
    if (noAgent) return ""
    return Model.summary(snap, tr)
  }

  function warning() {
    if (noAgent) return strings.t("missing")
    if (actionError) return actionError
    if (!snap) return ""
    if (snap.error) return strings.t("listError").arg(snap.error)
    if (Model.serviceStopped(snap)) return strings.t("serviceStopped")
    return ""
  }

  Process {
    id: reading
    command: [root.cli, "json"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        var d = Model.parse(text)
        root.loaded = true
        if (d === null) return  // broken agent: keep the last snap
        root.noAgent = false
        root.snap = d
      }
    }
    onExited: function(code) { if (code === 127 || code === 255) { root.noAgent = true; root.loaded = true } }
  }

  Process {
    id: running
    stderr: StdioCollector {
      waitForEnd: true
      onStreamFinished: root.actionError = text.trim().replace(/^tasks: /, "")
    }
    onExited: function(code) {
      if (code === 0) root.actionError = ""
      root.leaving = ({})
      root.read()
      root.next()
    }
  }

  // Lets the slide-out play before the action runs.
  Timer {
    id: delay
    interval: Style.duration(170)
    onTriggered: {
      var todo = root.pending
      root.pending = []
      for (var i = 0; i < todo.length; i++) root.run(todo[i])
    }
  }

  Timer { id: freshReset; interval: 900; onTriggered: root.fresh = ({}) }

  // The file changes -> read again at once; the timer is only a fallback and
  // keeps the "time has passed" state fresh.
  Commons.WatchedFile {
    id: watched
    path: root.snap && root.snap.file ? root.snap.file : root.home + "/.config/tasks/tasks.json"
    onTextChanged: root.read()
  }

  Timer {
    interval: root.opened ? 5000 : 30000
    repeat: true
    running: true
    triggeredOnStart: true
    onTriggered: root.read()
  }

  onOpenedChanged: if (opened) {
    entry.text = ""
    editingId = 0
    actionError = ""
    cursor = -1
    read()
    Qt.callLater(function() { entry.forceActiveFocus() })
  }

  // omarchy-shell odiegomadureira.tasks toggle: good for a keyboard shortcut.
  ShellIpc {
    target: root.ipcTarget
    function open(): void { root.open() }
    function close(): void { root.close() }
    function show(): void { root.open() }
    function hide(): void { root.close() }
    function toggle(): void { root.toggle() }
  }

  // ---- Bar ------------------------------------------------------------------

  BarIconButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: Model.glyph.tasks
    foreground: root.attention ? root.urgent : root.barForeground
    tooltipText: root.opened ? "" : Model.tip(root.snap, root.tr)
    onPressed: function(mouseButton) { root.toggle() }
  }

  // ---- Panel ----------------------------------------------------------------

  // Gets the keys before the field; what it does not accept becomes text.
  Item {
    id: keys
    Keys.onPressed: function(event) {
      var empty = entry.text === ""
      var onRow = empty && root.cursor >= 0
      var current = onRow ? root.items[root.cursor] : null
      switch (event.key) {
      case Qt.Key_Escape:
        if (root.editingId > 0) root.cancelEdit()
        else if (!empty) entry.text = ""
        else if (root.cursor >= 0) root.cursor = -1
        else root.close()
        event.accepted = true; break
      case Qt.Key_Down:
        root.move(1); event.accepted = true; break
      case Qt.Key_Up:
        root.move(-1); event.accepted = true; break
      case Qt.Key_Return:
      case Qt.Key_Enter:
        if (!empty) root.submit()
        else if (current) root.toggleTask(current.id)
        event.accepted = true; break
      case Qt.Key_Delete:
        if (current) { root.remove(current.id); event.accepted = true }
        break
      case Qt.Key_Tab:
      case Qt.Key_Backtab:
        root.switchPanel((event.modifiers & Qt.ShiftModifier) || event.key === Qt.Key_Backtab ? -1 : 1)
        event.accepted = true; break
      default:
        if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_E) {
          root.editFile(); event.accepted = true
        } else if (current && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier))) {
          var k = event.text.toLowerCase()
          if (k === "e") { root.startEdit(current); event.accepted = true }
          else if (k === "s") { root.snooze(current.id, "1h"); event.accepted = true }
          else if (k === "t") { root.snooze(current.id, "tomorrow"); event.accepted = true }
          else if (k === "m") { root.snooze(current.id, "monday"); event.accepted = true }
        }
      }
    }
  }

  KeyboardPanel {
    id: panel
    anchorItem: button
    owner: root
    bar: root.bar
    open: root.opened
    focusTarget: entry
    contentWidth: panel.fittedContentWidth(Style.space(440))
    contentHeight: panel.fittedContentHeight(column.implicitHeight, Style.space(720))

    Flickable {
      id: flick
      anchors.fill: parent
      contentWidth: width
      contentHeight: column.implicitHeight
      clip: true
      boundsBehavior: Flickable.StopAtBounds
      flickableDirection: Flickable.VerticalFlick
      interactive: contentHeight > height
      QQC.ScrollBar.vertical: QQC.ScrollBar { policy: QQC.ScrollBar.AsNeeded }

      Column {
        id: column
        x: Style.space(2)
        width: flick.width - Style.space(4) - (flick.interactive ? Style.space(8) : 0)
        spacing: Style.space(12)

        PanelHero {
          width: parent.width
          title: strings.t("title")
          meta: root.summaryText()
          foreground: root.foreground
          fontFamily: root.fontFamily
          iconComponent: Component {
            Text {
              textFormat: Text.PlainText
              text: Model.glyph.tasks
              color: root.attention ? root.urgent : root.foreground
              font.family: root.fontFamily
              font.pixelSize: Style.font.display
            }
          }
        }

        // New task (or the edit of one): day, time, #tags, ! and repeat at the end of the text.
        Rectangle {
          width: parent.width
          height: entry.implicitHeight + Style.space(16)
          radius: Style.cornerRadius
          color: root.editingId > 0 ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.06) : "transparent"
          border.width: 1
          border.color: Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, entry.activeFocus ? 0.45 : 0.2)

          FilterInput {
            id: entry
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: Style.space(10)
            anchors.rightMargin: Style.space(10)
            keyHandler: keys
            color: root.foreground
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
            onTextChanged: if (text !== "" && root.editingId === 0) root.cursor = -1
          }

          Plain {
            anchors.fill: entry
            verticalAlignment: Text.AlignVCenter
            visible: entry.text === "" && !entry.preeditText
            text: root.editingId > 0 ? strings.t("editingPlaceholder") : strings.t("placeholder")
            opacity: 0.5
            elide: Text.ElideRight
          }
        }

        Plain {
          visible: root.editingId > 0
          width: parent.width
          text: strings.t("editing")
          color: root.dim
          font.pixelSize: Style.font.caption
        }

        // Filter by tag.
        Flow {
          visible: !!root.snap && root.snap.tags.length > 0
          width: parent.width
          spacing: Style.space(6)

          Repeater {
            model: root.snap ? [""].concat(root.snap.tags) : []

            Rectangle {
              id: chip
              required property string modelData
              readonly property bool on: root.tagFilter === modelData
              width: chipText.implicitWidth + Style.space(16)
              height: chipText.implicitHeight + Style.space(8)
              radius: height / 2
              color: on ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.2) : "transparent"
              border.width: 1
              border.color: Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, on ? 0.5 : 0.2)

              Plain {
                id: chipText
                anchors.centerIn: parent
                text: chip.modelData === "" ? strings.t("filter.all") : "#" + chip.modelData
                font.pixelSize: Style.font.bodySmall
                color: chip.on ? root.foreground : root.dim
              }

              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: root.tagFilter = chip.modelData
              }
            }
          }
        }

        Plain {
          visible: root.warning() !== ""
          width: parent.width - (root.loaded && !root.noAgent && !!root.snap && !root.snap.error && Model.serviceStopped(root.snap) && !root.actionError ? Style.space(32) : 0)
          text: Model.glyph.alert + "  " + root.warning()
          color: root.urgent
          font.pixelSize: Style.font.bodySmall
          wrapMode: Text.WordWrap

          PanelActionButton {
            visible: root.loaded && !root.noAgent && !!root.snap && !root.snap.error && Model.serviceStopped(root.snap) && !root.actionError
            anchors.left: parent.right
            anchors.leftMargin: Style.space(4)
            anchors.verticalCenter: parent.verticalCenter
            iconText: Model.glyph.restart
            tooltipText: strings.t("restartService")
            foreground: root.foreground
            fontFamily: root.fontFamily
            onClicked: Quickshell.execDetached(["systemctl", "--user", "restart", "tasks.service"])
          }
        }

        Plain {
          visible: root.loaded && !root.noAgent && !!root.snap && root.snap.tasks_today.length + root.snap.overdue.length + root.snap.stale.length + root.snap.upcoming.length === 0
          width: parent.width
          text: strings.t("empty")
          color: root.dim
          font.pixelSize: Style.font.bodySmall
        }

        Section {
          key: "overdue"
          title: strings.t("sec.overdue")
          withDay: true
          urgentTitle: true
          actions: [
            { icon: Model.glyph.moveDay, tip: strings.t("action.moveToday"), run: ["reschedule-overdue", "--to", "today"] }
          ]
        }
        Section {
          key: "stale"
          title: strings.t("sec.stale").replace("%1", root.sec.stale.count)
          collapsible: true
          expanded: root.showStale
          countHidden: root.sec.stale.count
          withDay: true
          urgentTitle: true
          onToggled: root.showStale = !root.showStale
          actions: [
            { icon: Model.glyph.moveDay, tip: strings.t("action.moveToday"), run: ["reschedule-overdue", "--to", "today", "--stale"] },
            { icon: Model.glyph.archive, tip: strings.t("action.archive"), run: ["archive-stale"] }
          ]
        }
        Section { key: "today"; title: strings.t("sec.today"); withDay: false }
        Section { key: "upcoming"; title: strings.t("sec.upcoming"); withDay: true }
        Section {
          key: "done"
          title: strings.t("sec.done").replace("%1", root.sec.done.count)
          collapsible: true
          expanded: root.showDone
          countHidden: root.sec.done.count
          withDay: true
          onToggled: root.showDone = !root.showDone
        }

        PanelSeparator { foreground: root.foreground }

        RowLayout {
          width: parent.width
          spacing: Style.space(10)

          Plain {
            Layout.fillWidth: true
            text: strings.t("hint")
            color: root.dim
            font.pixelSize: Style.font.caption
            wrapMode: Text.WordWrap
          }

          PanelActionButton {
            iconText: Model.glyph.edit
            tooltipText: strings.t("action.editFile")
            foreground: root.foreground
            fontFamily: root.fontFamily
            onClicked: root.editFile()
          }
        }
      }
    }
  }

  // ---- Components -----------------------------------------------------------

  component Plain: Text {
    textFormat: Text.PlainText
    color: root.foreground
    font.family: root.fontFamily
    font.pixelSize: Style.font.body
  }

  // One section (Overdue, Today, ...). `start` = position of its first row in
  // the single list the keyboard cursor walks.
  component Section: Column {
    id: section
    property string key
    property string title
    property bool withDay: false
    property bool urgentTitle: false
    property bool collapsible: false
    property bool expanded: true
    property int countHidden: 0
    property var actions: []
    signal toggled()

    readonly property var list: root.sec[key].list
    readonly property int start: root.sec[key].start

    visible: collapsible ? countHidden > 0 : list.length > 0
    width: column.width
    spacing: Style.space(2)

    RowLayout {
      width: parent.width
      spacing: Style.space(4)

      PanelSectionHeader {
        Layout.fillWidth: true
        text: (section.collapsible ? (section.expanded ? Model.glyph.open : Model.glyph.closed) + "  " : "") + section.title
        foreground: section.urgentTitle ? root.urgent : root.foreground
        fontFamily: root.fontFamily

        MouseArea {
          anchors.fill: parent
          enabled: section.collapsible
          cursorShape: section.collapsible ? Qt.PointingHandCursor : Qt.ArrowCursor
          onClicked: section.toggled()
        }
      }

      Repeater {
        model: section.expanded || !section.collapsible ? section.actions : []

        PanelActionButton {
          required property var modelData
          iconText: modelData.icon
          tooltipText: modelData.tip
          foreground: root.foreground
          fontFamily: root.fontFamily
          onClicked: root.run(modelData.run)
        }
      }
    }

    Repeater {
      model: section.list

      Rectangle {
        id: row
        required property var modelData
        required property int index
        readonly property int position: section.start + index
        readonly property bool current: position === root.cursor
        readonly property bool isDone: !!modelData.done
        readonly property string subline: [section.withDay ? Model.timeLine(modelData, true, root.tr) : "", Model.details(modelData, root.tr)].filter(function(x) { return x !== "" }).join("  ·  ")
        property int hovering: 0
        readonly property bool highlight: current || area.containsMouse || hovering > 0
        // 0 = in place, 1 = slid out (down and faded); `appear` goes 0 -> 1 when
        // the row has just arrived from another place.
        property real away: root.leaving[modelData.id] === true ? 1 : 0
        property real appear: 1

        Behavior on away { NumberAnimation { duration: Style.duration(160); easing.type: Easing.OutCubic } }
        NumberAnimation { id: arrive; target: row; property: "appear"; from: 0; to: 1; duration: Style.duration(220); easing.type: Easing.OutCubic }
        Component.onCompleted: if (root.fresh[modelData.id] === true) arrive.start()

        opacity: (1 - away) * appear
        transform: Translate { y: row.away * Style.space(14) - (1 - row.appear) * Style.space(14) }

        width: section.width
        height: Math.max(texts.implicitHeight, box.implicitHeight) + Style.space(10)
        radius: Style.cornerRadius
        color: highlight ? Qt.rgba(root.foreground.r, root.foreground.g, root.foreground.b, 0.12) : "transparent"

        MouseArea {
          id: area
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: Qt.PointingHandCursor
          onClicked: root.toggleTask(row.modelData.id)
        }

        RowLayout {
          anchors.fill: parent
          anchors.leftMargin: Style.space(8)
          anchors.rightMargin: Style.space(4)
          spacing: Style.space(10)

          Plain {
            id: box
            Layout.alignment: Qt.AlignVCenter
            text: row.isDone ? Model.glyph.done : Model.glyph.pending
            color: row.isDone ? root.dim : root.foreground
            font.pixelSize: Style.font.icon
          }

          Column {
            id: texts
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignVCenter

            Plain {
              width: parent.width
              text: (row.modelData.high ? Model.glyph.flag + " " : "") + row.modelData.title
              color: row.isDone ? root.dim : (row.modelData.high ? root.urgent : root.foreground)
              font.strikeout: row.isDone
              elide: Text.ElideRight
            }

            Plain {
              visible: row.subline !== ""
              width: parent.width
              text: row.subline
              color: root.dim
              font.pixelSize: Style.font.caption
              elide: Text.ElideRight
            }
          }

          Plain {
            Layout.alignment: Qt.AlignVCenter
            visible: text !== "" && !row.highlight && !section.withDay
            text: Model.timeLine(row.modelData, section.withDay, root.tr)
            color: row.modelData.passed ? root.urgent : root.dim
            font.pixelSize: Style.font.bodySmall
          }

          PanelActionButton {
            Layout.alignment: Qt.AlignVCenter
            visible: !row.isDone && row.highlight
            onHovered: function(over) { row.hovering += over ? 1 : -1 }
            iconText: Model.glyph.edit
            tooltipText: strings.t("action.edit")
            foreground: root.foreground
            fontFamily: root.fontFamily
            onClicked: root.startEdit(row.modelData)
          }

          PanelActionButton {
            Layout.alignment: Qt.AlignVCenter
            visible: !row.isDone && row.highlight
            onHovered: function(over) { row.hovering += over ? 1 : -1 }
            iconText: Model.glyph.snooze
            tooltipText: strings.t("action.snooze")
            foreground: root.foreground
            fontFamily: root.fontFamily
            onClicked: root.snooze(row.modelData.id, "1h")
          }

          PanelActionButton {
            Layout.alignment: Qt.AlignVCenter
            visible: row.highlight
            onHovered: function(over) { row.hovering += over ? 1 : -1 }
            iconText: Model.glyph.trash
            tooltipText: strings.t("action.delete")
            foreground: root.foreground
            hoverColor: root.urgent
            fontFamily: root.fontFamily
            onClicked: root.remove(row.modelData.id)
          }
        }
      }
    }
  }
}
