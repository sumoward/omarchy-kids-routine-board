.pragma library

function neutralizeMarkup(value) {
    return String(value === undefined || value === null ? "" : value)
        .replace(/&/g, "&amp;")
        .replace(/</g, "&lt;")
        .replace(/>/g, "&gt;")
}

function formatDuration(totalSeconds) {
    var secs = Math.max(0, Math.floor(Number(totalSeconds) || 0))
    var mins = Math.floor(secs / 60)
    var rem = secs % 60
    return mins + ":" + (rem < 10 ? "0" + rem : String(rem))
}

function formatMinuteOfDay(minute) {
    var m = Math.max(0, Math.min(1439, Math.floor(Number(minute) || 0)))
    var h = Math.floor(m / 60)
    var rem = m % 60
    return (h < 10 ? "0" + h : String(h)) + ":" + (rem < 10 ? "0" + rem : String(rem))
}

function barLabel(summary, showNextStep, vertical) {
    if (!summary) {
        return "★"
    }
    var done = Number(summary.completedCount || 0)
    var total = Number(summary.totalCount || 0)
    var progress = total > 0 ? (done + "/" + total + " ★") : (String(summary.starBalance || 0) + " ★")

    if (vertical) {
        return progress
    }

    var icon = summary.routineIcon ? String(summary.routineIcon) + " " : ""
    if (showNextStep && summary.nextStep && summary.nextStep.label) {
        var stepIcon = summary.nextStep.icon ? String(summary.nextStep.icon) + " " : ""
        var stepLabel = String(summary.nextStep.label)
        if (stepLabel.length > 18) {
            stepLabel = stepLabel.slice(0, 17) + "…"
        }
        return neutralizeMarkup(icon + progress + " · " + stepIcon + stepLabel)
    }

    return neutralizeMarkup(icon + progress)
}

function barTooltip(summary) {
    if (!summary) {
        return "Kids Routine Board"
    }
    var lines = []
    var childLine = (summary.childAvatar ? summary.childAvatar + " " : "") + (summary.childName || "Child")
    if (summary.routineName) {
        childLine += " — " + summary.routineName
    }
    lines.push(childLine)
    lines.push("Progress: " + (summary.completedCount || 0) + "/" + (summary.totalCount || 0)
        + "  |  Stars: " + (summary.starBalance || 0) + " ★"
        + "  |  Streak: " + (summary.currentStreak || 0) + "d")
    if (summary.nextStep && summary.nextStep.label) {
        lines.push("Next: " + (summary.nextStep.icon ? summary.nextStep.icon + " " : "") + summary.nextStep.label)
    } else if (summary.totalCount > 0 && summary.completedCount >= summary.totalCount) {
        lines.push("All steps complete!")
    } else if (summary.nextRoutineName && summary.minutesUntilNext > 0) {
        lines.push("Up next: " + summary.nextRoutineName + " in " + summary.minutesUntilNext + "m")
    }
    return neutralizeMarkup(lines.join("\n"))
}
