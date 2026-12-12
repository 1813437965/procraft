package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.LayerType
import io.github.artcraftandroid.procraft.core.ToolKind

/** What a QuickMenu button's action goes back to: the brush chosen before this one, the onion skin frames before they were turned off. */
class QuickKept {
    var brushBefore: Pair<UInt, UInt>? = null
    var onionFrames: UInt = 1u
}

/** What the app shows once [quickCommand] has run an action on the canvas. */
sealed interface QuickAfter {
    /** The canvas changed: what reads it reads again. */
    data object Changed : QuickAfter

    /** The view settles somewhere new: what is drawn over the canvas follows it. */
    data object ViewSettles : QuickAfter

    /** The next touch on the canvas picks a colour, under the held finger's ring. */
    data object PickNext : QuickAfter

    /** Another frame is the current one (playing stops). */
    data object Frame : QuickAfter

    /** Layer [id]'s opacity, over its blend modes in the Layers sheet. */
    data class Opacity(val id: ULong) : QuickAfter

    /** The notice says [words] (the core's). */
    data class Told(val words: String) : QuickAfter

    /** The colour before this one is painted with, the paint tool chosen and the panels closed. */
    data object PaintColour : QuickAfter

    /** QuickShape on a stroke held still turns on or off. */
    data object ShapeHold : QuickAfter

    /** Nothing to do (no layer, no frame to go to, nothing before). */
    data object Nothing : QuickAfter
}

/** The layer a layer's mask is on; any other layer itself. */
private fun ownerOf(l: io.github.artcraftandroid.procraft.core.LayerInfo, all: List<io.github.artcraftandroid.procraft.core.LayerInfo>) =
    if (l.kind == LayerType.MASK) all.firstOrNull { it.id == l.parent } ?: l else l

/**
 * Runs [run] on the canvas [s] by the shared core's commands, as the tablet app's buttons do; the
 * brush and onion skins before come from [kept], the colour before from [previousColour] (the
 * colour history's swap: the colour in use, whether a mask is painted, gives the one before).
 * Actions that aren't these (the panels', the tools', the layers' others) answer [QuickAfter.Nothing].
 */
fun quickCommand(run: QuickRun, s: CanvasSessionInterface, kept: QuickKept, previousColour: (UInt, Boolean) -> UInt? = { _, _ -> null }): QuickAfter {
    val layers by lazy { s.layers() }
    val current by lazy { layers.firstOrNull { it.current } }
    return when (run) {
        QuickRun.ActualSize -> {
            s.settleToActualSize()
            QuickAfter.ViewSettles
        }
        QuickRun.AlphaLock -> current?.let { s.setLayerAlphaLock(it.id, !it.alphaLock); QuickAfter.Changed } ?: QuickAfter.Nothing
        // drawing assist is the layer's (a mask's layer's), the guide's switch in the editor
        QuickRun.DrawingAssist -> current?.let { s.setGuideAssisted(!ownerOf(it, layers).assisted); QuickAfter.Changed } ?: QuickAfter.Nothing
        QuickRun.Eyedropper -> {
            s.setPickNext(true)
            QuickAfter.PickNext
        }
        QuickRun.FillLayer -> current?.let { s.fillLayer(it.id); QuickAfter.Changed } ?: QuickAfter.Nothing
        QuickRun.LayerOpacity -> current?.takeIf { it.kind != LayerType.MASK }?.let { QuickAfter.Opacity(it.id) } ?: QuickAfter.Nothing
        QuickRun.NextFrame, QuickRun.PreviousFrame -> {
            val at = s.currentFrame()?.toInt() ?: return QuickAfter.Nothing
            val frames = s.animationFrames()
            val to = (at + if (run == QuickRun.NextFrame) 1 else -1).coerceIn(0, (frames.size - 1).coerceAtLeast(0))
            val id = frames.getOrNull(to) ?: return QuickAfter.Nothing
            if (to != at && s.selectLayer(id)) QuickAfter.Frame else QuickAfter.Nothing
        }
        // off, keeping how many there were; on again, as many
        QuickRun.OnionSkin -> {
            val a = s.animationSettings() ?: return QuickAfter.Nothing
            if (a.onionFrames > 0u) {
                kept.onionFrames = a.onionFrames
                s.setAnimationSettings(a.copy(onionFrames = 0u))
            } else {
                s.setAnimationSettings(a.copy(onionFrames = kept.onionFrames))
            }
            QuickAfter.Changed
        }
        // back to the brush before, and again comes back here
        QuickRun.PreviousBrush -> {
            val (set, index) = kept.brushBefore ?: return QuickAfter.Nothing
            if (chooseBrush(s, kept, set, index)) QuickAfter.Changed else QuickAfter.Nothing
        }
        QuickRun.PreviousColour -> {
            val now = rgbOf(s.color()).toUInt()
            val before = previousColour(now, current?.kind == LayerType.MASK)?.toInt() ?: return QuickAfter.Nothing
            s.setColor(((before shr 16) and 0xFF) / 255f, ((before shr 8) and 0xFF) / 255f, (before and 0xFF) / 255f)
            s.setTool(ToolKind.PAINT)
            QuickAfter.PaintColour
        }
        QuickRun.QuickShapeHold -> QuickAfter.ShapeHold
        // the last stroke snaps to the shape it looks like, if nothing has been done since
        QuickRun.QuickShapeStroke -> s.quickshapeLast()?.let { QuickAfter.Changed } ?: QuickAfter.Nothing
        QuickRun.SelectContents -> current?.let { s.selectLayerContents(it.id); QuickAfter.Changed } ?: QuickAfter.Nothing
        QuickRun.Solo -> current?.let { s.holdVisibility(it.id) }?.let { QuickAfter.Told(it) } ?: QuickAfter.Nothing
        else -> QuickAfter.Nothing
    }
}

/** Brush [index] of set [set] chosen for the tool, the one it had kept as the brush before (for Previous brush). */
fun chooseBrush(s: CanvasSessionInterface, kept: QuickKept, set: UInt, index: UInt): Boolean {
    val now = s.currentBrush()
    if (!s.selectBrush(set, index)) return false
    if (now.set != set || now.index != index) kept.brushBefore = now.set to now.index
    return true
}
