package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.AnimationPlayback
import io.github.artcraftandroid.procraft.core.AnimationSettings
import io.github.artcraftandroid.procraft.core.BrushInfo
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.LayerType
import io.github.artcraftandroid.procraft.core.QuickAction
import io.github.artcraftandroid.procraft.core.QuickShapeInfo
import io.github.artcraftandroid.procraft.core.QuickShapeKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.lang.reflect.Proxy

/**
 * Set Action's buttons that Pocket now runs: each asks the shared core for what the tablet's does,
 * checked on a stand-in canvas that writes down every command it is given (the core isn't loaded
 * in these tests).
 */
class PocketQuickActionsTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"

    /** A canvas that answers from [answers] (by command name) and keeps the commands it is given, in order. */
    private class Canvas(val answers: Map<String, Any?> = emptyMap()) {
        val calls = mutableListOf<String>()
        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            // Kotlin's unsigned arguments give the method a suffixed name
            val name = m.name.substringBefore('-')
            calls += name + (args ?: emptyArray()).joinToString(", ", "(", ")")
            answers[name] ?: when (m.returnType) {
                Boolean::class.javaPrimitiveType -> false
                Int::class.javaPrimitiveType -> 0
                Long::class.javaPrimitiveType -> 0L
                Float::class.javaPrimitiveType -> 0f
                Double::class.javaPrimitiveType -> 0.0
                else -> null
            }
        } as CanvasSessionInterface

        /** The commands but the readings, which change nothing. */
        val changes get() = calls.filterNot { it.startsWith("layers(") || it.startsWith("color(") || it.startsWith("currentBrush(") || it.startsWith("animation") || it.startsWith("currentFrame(") }
    }

    private fun layer(id: ULong, current: Boolean = true, kind: LayerType = LayerType.PAINT, alphaLock: Boolean = false, assisted: Boolean = false, parent: ULong? = null) = LayerInfo(
        id = id, name = "Layer $id", visible = true, opacity = 1f, blend = 0u, alphaLock = alphaLock, clipped = false, locked = false,
        current = current, picked = false, reference = false, `private` = false, assisted = assisted, kind = kind, parent = parent,
        collapsed = false, text = false, pluginKind = null, depth = 0u, soloedOut = false, canMerge = true, canCombine = true, canClip = true,
    )

    private fun animation(onion: UInt) = AnimationSettings(
        fps = 15u, onionFrames = onion, onionOpacity = 0.6f, playback = AnimationPlayback.LOOP, blendPrimary = false,
        before = listOf(1f, 0f, 0f), after = listOf(0f, 1f, 0f), background = false, foreground = false, pages = false,
    )

    private fun run(a: QuickAction, c: Canvas, kept: QuickKept = QuickKept(), previous: (UInt, Boolean) -> UInt? = { _, _ -> null }) =
        quickCommand(quickRun(a), c.session, kept, previous)

    private val painting = mapOf("layers" to listOf(layer(3u, current = false), layer(7u)))

    @Test
    fun actualSizeSettlesTheViewToAPixelAPixel() {
        val c = Canvas()
        assertEquals(QuickAfter.ViewSettles, run(QuickAction.ACTUAL_SIZE, c))
        assertEquals(listOf("settleToActualSize()"), c.calls)
    }

    @Test
    fun alphaLockTurnsTheCurrentLayersLockOverAndBack() {
        val off = Canvas(painting)
        assertEquals(QuickAfter.Changed, run(QuickAction.ALPHA_LOCK, off))
        assertEquals(listOf("setLayerAlphaLock(7, true)"), off.changes)
        val on = Canvas(mapOf("layers" to listOf(layer(7u, alphaLock = true))))
        run(QuickAction.ALPHA_LOCK, on)
        assertEquals(listOf("setLayerAlphaLock(7, false)"), on.changes)
        // no layer in use: nothing
        assertEquals(QuickAfter.Nothing, run(QuickAction.ALPHA_LOCK, Canvas(mapOf("layers" to emptyList<LayerInfo>()))))
    }

    @Test
    fun drawingAssistTurnsTheLayersAssistOverAMasksOnItsLayer() {
        val c = Canvas(painting)
        assertEquals(QuickAfter.Changed, run(QuickAction.DRAWING_ASSIST, c))
        assertEquals(listOf("setGuideAssisted(true)"), c.changes)
        // a mask in use: its layer's (assisted already) is turned off
        val mask = Canvas(mapOf("layers" to listOf(layer(7u, current = false, assisted = true), layer(9u, kind = LayerType.MASK, parent = 7u))))
        run(QuickAction.DRAWING_ASSIST, mask)
        assertEquals(listOf("setGuideAssisted(false)"), mask.changes)
    }

    @Test
    fun eyedropperMakesTheNextTouchPickAColour() {
        val c = Canvas()
        assertEquals(QuickAfter.PickNext, run(QuickAction.EYEDROPPER, c))
        assertEquals(listOf("setPickNext(true)"), c.calls)
    }

    @Test
    fun fillLayerFillsTheCurrentLayer() {
        val c = Canvas(painting)
        assertEquals(QuickAfter.Changed, run(QuickAction.FILL_LAYER, c))
        assertEquals(listOf("fillLayer(7)"), c.changes)
    }

    @Test
    fun layerOpacityOpensTheLayersOpacityAndChangesNothingYet() {
        val c = Canvas(painting)
        assertEquals(QuickAfter.Opacity(7u), run(QuickAction.LAYER_OPACITY, c))
        assertTrue(c.changes.isEmpty())
        // a mask has no opacity of its own
        assertEquals(QuickAfter.Nothing, run(QuickAction.LAYER_OPACITY, Canvas(mapOf("layers" to listOf(layer(9u, kind = LayerType.MASK, parent = 7u))))))
        // the sheet opens on it, its blend modes under the opacity
        val vm = File("$dir/PocketViewModel.kt").readText()
        assertTrue(vm.contains("is QuickAfter.Opacity -> { opacityAsked = after.id; open(Panel.Layers); return }"))
        val layers = File("$dir/PocketLayers.kt").readText()
        assertTrue(layers.contains("val asked = vm.opacityAsked ?: return@LaunchedEffect"))
        assertTrue(layers.contains("blend = asked"))
    }

    @Test
    fun nextAndPreviousFrameStepAlongTheFramesAndStopAtTheEnds() {
        val frames = mapOf("animationFrames" to listOf(10uL, 11uL, 12uL), "currentFrame" to 1u, "selectLayer" to true)
        val next = Canvas(frames)
        assertEquals(QuickAfter.Frame, run(QuickAction.NEXT_FRAME, next))
        assertEquals(listOf("selectLayer(12)"), next.changes)
        val previous = Canvas(frames)
        assertEquals(QuickAfter.Frame, run(QuickAction.PREVIOUS_FRAME, previous))
        assertEquals(listOf("selectLayer(10)"), previous.changes)
        // at the last frame Next goes nowhere; at the first, Previous
        val last = Canvas(frames + ("currentFrame" to 2u))
        assertEquals(QuickAfter.Nothing, run(QuickAction.NEXT_FRAME, last))
        assertTrue(last.changes.isEmpty())
        val first = Canvas(frames + ("currentFrame" to 0u))
        assertEquals(QuickAfter.Nothing, run(QuickAction.PREVIOUS_FRAME, first))
        // Animation Assist off: no frames
        assertEquals(QuickAfter.Nothing, run(QuickAction.NEXT_FRAME, Canvas()))
    }

    @Test
    fun onionSkinTurnsOffAndBackToAsManyFrames() {
        val kept = QuickKept()
        val on = Canvas(mapOf("animationSettings" to animation(4u)))
        assertEquals(QuickAfter.Changed, run(QuickAction.ONION_SKIN, on, kept))
        assertEquals(listOf("setAnimationSettings(${animation(0u)})"), on.changes)
        assertEquals(4u, kept.onionFrames)
        val off = Canvas(mapOf("animationSettings" to animation(0u)))
        run(QuickAction.ONION_SKIN, off, kept)
        assertEquals(listOf("setAnimationSettings(${animation(4u)})"), off.changes)
        // never set: one frame, as the tablet
        val fresh = Canvas(mapOf("animationSettings" to animation(0u)))
        run(QuickAction.ONION_SKIN, fresh)
        assertEquals(listOf("setAnimationSettings(${animation(1u)})"), fresh.changes)
        assertEquals(QuickAfter.Nothing, run(QuickAction.ONION_SKIN, Canvas()))
    }

    @Test
    fun previousBrushGoesBackToTheBrushBeforeAndAgainComesBack() {
        val kept = QuickKept()
        val c = Canvas(mapOf("currentBrush" to BrushInfo(0u, 1u, "Echidna"), "selectBrush" to true))
        // nothing chosen yet: nothing to go back to
        assertEquals(QuickAfter.Nothing, run(QuickAction.PREVIOUS_BRUSH, c, kept))
        // a brush chosen in the library (set 2, brush 5) keeps the one it had
        assertTrue(chooseBrush(c.session, kept, 2u, 5u))
        assertEquals(0u to 1u, kept.brushBefore)
        val back = Canvas(mapOf("currentBrush" to BrushInfo(2u, 5u, "Scopus"), "selectBrush" to true))
        assertEquals(QuickAfter.Changed, run(QuickAction.PREVIOUS_BRUSH, back, kept))
        assertEquals(listOf("selectBrush(0, 1)"), back.changes)
        // and the one left is the one to come back to
        assertEquals(2u to 5u, kept.brushBefore)
        // the same brush again keeps the one before
        val same = Canvas(mapOf("currentBrush" to BrushInfo(0u, 1u, "Echidna"), "selectBrush" to true))
        chooseBrush(same.session, kept, 0u, 1u)
        assertEquals(2u to 5u, kept.brushBefore)
        // the library's taps and a brush button go through it
        assertTrue(File("$dir/PocketBrushes.kt").readText().contains("vm.selectBrush(b.set, b.index)"))
        assertTrue(File("$dir/PocketViewModel.kt").readText().contains("chooseBrush(s, quickKept, b.set, b.index)"))
    }

    @Test
    fun previousColorPaintsWithTheColourBeforeAsTheHistorySwapsThem() {
        var asked: Pair<UInt, Boolean>? = null
        val c = Canvas(painting + ("color" to listOf(1f, 0f, 0f)))
        val after = run(QuickAction.SWAP_COLORS, c) { now, mask -> asked = now to mask; 0x00FF00u }
        assertEquals(QuickAfter.PaintColour, after)
        assertEquals(0xFF0000u to false, asked)
        assertEquals(listOf("setColor(0.0, 1.0, 0.0)", "setTool(PAINT)"), c.changes)
        // painting a mask: the mask's own history
        run(QuickAction.SWAP_COLORS, Canvas(mapOf("layers" to listOf(layer(9u, kind = LayerType.MASK)), "color" to listOf(0f, 0f, 0f)))) { now, mask -> asked = now to mask; null }
        assertEquals(0u to true, asked)
        // nothing before it: nothing changes
        val none = Canvas(painting + ("color" to listOf(0f, 0f, 1f)))
        assertEquals(QuickAfter.Nothing, run(QuickAction.SWAP_COLORS, none))
        assertTrue(none.changes.isEmpty())
        assertTrue(File("$dir/PocketViewModel.kt").readText().contains("colourHistory.swapPrevious(now, mask)"))
    }

    @Test
    fun quickShapeTurnsTheHeldStrokesSnapOffAndOn() {
        val c = Canvas()
        assertEquals(QuickAfter.ShapeHold, run(QuickAction.QUICKSHAPE_ON, c))
        assertTrue(c.calls.isEmpty())
        // the touches snap a held stroke only while it is on (on at first)
        assertTrue(pocketTouchSettings(PocketDelays()).drawAndHold)
        assertFalse(pocketTouchSettings(PocketDelays(), shapeHold = false).drawAndHold)
        val vm = File("$dir/PocketViewModel.kt").readText()
        assertTrue(vm.contains("pocketTouchSettings(delays, quickShapeHold)"))
        assertTrue(vm.contains("quickShapeHold = !quickShapeHold"))
    }

    @Test
    fun quickShapeStrokeSnapsTheLastStroke() {
        val shape = QuickShapeInfo(QuickShapeKind.LINE, listOf(QuickShapeKind.LINE), emptyList(), emptyList())
        val c = Canvas(mapOf("quickshapeLast" to shape))
        assertEquals(QuickAfter.Changed, run(QuickAction.QUICKSHAPE, c))
        assertEquals(listOf("quickshapeLast()"), c.calls)
        // something done since (or no stroke): nothing snaps
        assertEquals(QuickAfter.Nothing, run(QuickAction.QUICKSHAPE, Canvas()))
    }

    @Test
    fun selectLayerContentsSelectsWhatTheCurrentLayerHolds() {
        val c = Canvas(painting)
        assertEquals(QuickAfter.Changed, run(QuickAction.SELECT_LAYER, c))
        assertEquals(listOf("selectLayerContents(7)"), c.changes)
    }

    @Test
    fun soloVisibilityShowsTheLayerAloneAndSaysSo() {
        val c = Canvas(painting + ("holdVisibility" to "Solo visibility on"))
        assertEquals(QuickAfter.Told("Solo visibility on"), run(QuickAction.SOLO, c))
        assertEquals(listOf("holdVisibility(7)"), c.changes)
        assertEquals(QuickAfter.Nothing, run(QuickAction.SOLO, Canvas(painting)))
    }

    @Test
    fun everyListedActionDoesSomethingButRecolor() {
        // the tablet's own (not on the phone's list), the adjustments' (their sheet) aside
        val notListed = setOf(QuickAction.FIT_CANVAS, QuickAction.LAYER_SELECT, QuickAction.COMPANION_MOVE, QuickAction.COMPANION_ZOOM)
        val idle = QuickAction.entries.filter { it !in notListed && quickRun(it) == QuickRun.Nothing }
        assertEquals(setOf(QuickAction.NONE, QuickAction.RECOLOR), idle.toSet())
        // what isn't one of these leaves the canvas alone
        val c = Canvas(painting)
        assertEquals(QuickAfter.Nothing, quickCommand(QuickRun.NewLayer, c.session, QuickKept()))
        assertTrue(c.calls.isEmpty())
        for (a in listOf(QuickAction.ACTUAL_SIZE, QuickAction.SOLO, QuickAction.SWAP_COLORS)) assertNotEquals(QuickRun.Nothing, quickRun(a))
        // the menu runs them by the shared core's commands
        val vm = File("$dir/PocketViewModel.kt").readText()
        assertTrue(vm.contains("quickCommand(run, s, quickKept)"))
        assertNull(QuickKept().brushBefore)
    }
}
