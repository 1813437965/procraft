package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.GestureAction
import io.github.artcraftandroid.procraft.core.TouchSettings
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.util.Locale

/** Actions › Prefs › Delays & Timers: each setting's range and how its value reads. */
enum class DelayRow(val label: String, val min: Float, val max: Float, val seconds: Boolean) {
    RapidUndo("Rapid Undo Delay", 0.1f, 1.5f, true),
    Eyedropper("Eyedropper Delay", 0.1f, 1.5f, true),
    QuickShape("QuickShape Delay", 0.1f, 1.5f, true),
    AutoHide("Auto-hide Interface", 0.5f, 4f, true),
    MaskVisibility("Selection mask visibility", 0.1f, 1f, false),
}

/** The delays and timers as set (seconds, or a fraction for the mask), first as the phone ships them. */
data class PocketDelays(
    val rapidUndo: Float = 0.65f,
    val eyedropper: Float = 0.40f,
    val quickShape: Float = 0.65f,
    val autoHide: Float = 0.66f,
    val maskVisibility: Float = 0.25f,
) {
    operator fun get(row: DelayRow): Float = when (row) {
        DelayRow.RapidUndo -> rapidUndo
        DelayRow.Eyedropper -> eyedropper
        DelayRow.QuickShape -> quickShape
        DelayRow.AutoHide -> autoHide
        DelayRow.MaskVisibility -> maskVisibility
    }

    /** These with [row] set to [value], kept within its range. */
    fun with(row: DelayRow, value: Float): PocketDelays {
        val v = if (value.isFinite()) value.coerceIn(row.min, row.max) else this[row]
        return when (row) {
            DelayRow.RapidUndo -> copy(rapidUndo = v)
            DelayRow.Eyedropper -> copy(eyedropper = v)
            DelayRow.QuickShape -> copy(quickShape = v)
            DelayRow.AutoHide -> copy(autoHide = v)
            DelayRow.MaskVisibility -> copy(maskVisibility = v)
        }
    }
}

/** Where [value] puts [row]'s slider (0..1). */
fun delaySlider(row: DelayRow, value: Float): Float = ((value - row.min) / (row.max - row.min)).coerceIn(0f, 1f)

/** [row]'s value at slider position [t] (0..1). */
fun delayAt(row: DelayRow, t: Float): Float = row.min + t.coerceIn(0f, 1f) * (row.max - row.min)

/** [row]'s value as it reads: seconds with two decimals, the mask a percentage with one. */
fun delayText(row: DelayRow, value: Float): String =
    if (row.seconds) String.format(Locale.ROOT, "%.2fs", value) else String.format(Locale.ROOT, "%.1f%%", value * 100f)

/**
 * The phone's touches: a finger paints, two and three fingers tap to undo and redo, a held finger
 * picks a colour, three fingers swiped down open Copy & Paste, after [d]'s delays; a stroke held
 * still snaps to a shape while [shapeHold] is on.
 */
fun pocketTouchSettings(d: PocketDelays, shapeHold: Boolean = true): TouchSettings = TouchSettings(
    fingerPaint = true,
    oneFingerPan = false,
    undoTaps = true,
    rotate = true,
    modelFingerPaint = false,
    drawAndHold = shapeHold,
    touch = null,
    pen = null,
    hold = GestureAction.EYEDROPPER,
    modifyTouch = GestureAction.EYEDROPPER,
    modifyPen = GestureAction.EYEDROPPER,
    fourTap = GestureAction.FULL_SCREEN,
    threeSwipe = GestureAction.COPY_PASTE,
    penButton = null,
    penSecondButton = null,
    scrub = true,
    liquifyRoll = true,
    hoverTouch = false,
    holdMs = d.eyedropper * 1000.0,
    quickshapeMs = d.quickShape * 1000.0,
    rapidUndoMs = d.rapidUndo * 1000.0,
    pointerFollowsTouch = false,
    penButtonDoes = null,
    penSecondButtonDoes = null,
    penButtonRuns = null,
    penSecondButtonRuns = null,
)

/** Delays & Timers: a second sheet over Actions, one card of five sliders, each its name and value over a full-width track. */
@Composable
fun DelaysSheet(vm: PocketViewModel) {
    PocketSheet(Detent.Half, {}, { vm.delaysOpen = false }, detents = listOf(Detent.Half)) {
        RowGroup {
            for (row in DelayRow.entries) {
                Box(Modifier.padding(horizontal = 16.dp, vertical = 3.dp).height(PocketSize.DelayRowPitch - 6.dp)) {
                    val v = vm.delays[row]
                    SliderRow(row.label, delaySlider(row, v), text = delayText(row, v), width = Dp.Unspecified) { vm.changeDelay(row, delayAt(row, it)) }
                }
            }
        }
    }
}

/**
 * Brush scaling's menu, floating over Prefs at its row: relative to the canvas (as the phone
 * ships) or to the screen, the chosen one checked. A tap picks and closes it; outside, closes it.
 */
@Composable
fun BrushScalingMenu(vm: PocketViewModel) {
    val s = PocketSize
    BoxWithConstraints(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { vm.brushScalingOpen = false } }) {
        CheckMenu(
            listOf("Relative to canvas", "Relative to screen"),
            if (vm.brushOnScreen) 1 else 0,
            Modifier.offset(maxWidth - s.MenuRight - s.MenuWidth, s.BrushScalingMenuTop),
        ) {
            vm.changeBrushScaling(it == 1)
            vm.brushScalingOpen = false
        }
    }
}

/**
 * A row of Actions whose value is picked from a menu: the value at the right in the accent colour;
 * a tap opens the menu at the row's right, as Brush scaling's, and a pick (or a tap beside it) closes it.
 */
@Composable
fun ChoiceRow(row: ActionRow.Choice) {
    val c = LocalPocketColors.current
    var open by remember { mutableStateOf(false) }
    Box {
        GroupRow(row.name, onClick = { open = true }) { Text(row.choices.getOrElse(row.chosen) { "" }, color = c.accent, fontSize = 17.sp) }
        if (open) {
            androidx.compose.ui.window.Popup(
                alignment = Alignment.TopEnd,
                onDismissRequest = { open = false },
                properties = androidx.compose.ui.window.PopupProperties(focusable = true),
            ) {
                CheckMenu(row.choices, row.chosen, Modifier.padding(end = PocketSize.MenuRight)) {
                    open = false
                    row.pick(it)
                }
            }
        }
    }
}

/** A floating menu of [choices], [chosen] checked: a tap on one picks it. */
@Composable
fun CheckMenu(choices: List<String>, chosen: Int, modifier: Modifier = Modifier, onPick: (Int) -> Unit) {
    val c = LocalPocketColors.current
    val s = PocketSize
    val shape = SmoothCornerShape(s.MenuCorner)
    Column(
        modifier.width(s.MenuWidth).shadow(14.dp, shape).clip(shape)
            .background(c.popup).padding(vertical = s.MenuInset, horizontal = s.MenuInset),
    ) {
        choices.forEachIndexed { i, label ->
            val on = i == chosen
            Row(
                Modifier.width(s.MenuWidth - s.MenuInset * 2).height(s.MenuRow).clickable { onPick(i) }.padding(start = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(label, Modifier.weight(1f), color = c.title, fontSize = 17.sp, maxLines = 1)
                Box(
                    Modifier.size(24.dp).clip(CircleShape).background(if (on) c.accent else androidx.compose.ui.graphics.Color.Transparent)
                        .then(if (on) Modifier else Modifier.border(1.5.dp, c.secondaryText, CircleShape)),
                    contentAlignment = Alignment.Center,
                ) {
                    if (on) Icon(PcIcons.Tick, null, Modifier.size(16.dp), tint = c.onAccent)
                }
                Box(Modifier.width(8.dp))
            }
        }
    }
}
