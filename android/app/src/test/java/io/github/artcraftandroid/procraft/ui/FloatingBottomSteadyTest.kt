package io.github.artcraftandroid.procraft.ui

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Discord ("Jiggle window": only the floating windows at the bottom, the Selection bar's in the video, shook): a piece at
 * the bottom floats by being drawn moved from where it is laid out, and where it is laid out is measured where it is
 * drawn, less the move. The move was drawn rounded to whole pixels but taken off unrounded, so a window whose place
 * wasn't a whole pixel from its home was measured a part of a pixel off, moved by that, measured off again: one pixel
 * back and forth every frame, without end, at any density but whole ones at whole-dp places.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FloatingBottomSteadyTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    /** What frames of a bottom window did: where its piece and its strip were drawn (pixels), and when it was measured anew. */
    private class Run(val piece: List<IntOffset>, val strip: List<Int>, val measuredAt: List<Int>)

    /**
     * [frames] frames of a bottom piece [size] (dp) laid out at [laidPx] (its top left, whole pixels), its window where
     * [floatAt] has it each frame (dp), at [density], step for step as FloatableBottom does it: the home measured,
     * the shift from it, the layer drawn moved by that, measured again.
     */
    private fun run(density: Float, laidPx: IntOffset, size: Offset, lift: Float, frames: Int, floatAt: (Int) -> Offset): Run {
        var measured: Rect? = null
        val piece = mutableListOf<IntOffset>()
        val strip = mutableListOf<Int>()
        val measuredAt = mutableListOf<Int>()
        for (frame in 0 until frames) {
            val home = measured?.translate(0f, -lift)
            val at = floatAt(frame)
            val shift = if (home != null) floatingShift(at.x, at.y, home) else Offset.Zero
            val moved = shiftPixels(shift, density)
            // drawn: the piece where it is laid out, moved; its strip over where it always is, moved
            piece += IntOffset(laidPx.x + moved.x, laidPx.y + moved.y)
            if (home != null) strip += moved.y + ((home.top - 24f) * density).roundToInt()
            // (laid out in whole pixels, as Compose lays out)
            val bounds = Rect(
                (laidPx.x + moved.x).toFloat(),
                (laidPx.y + moved.y).toFloat(),
                (laidPx.x + moved.x + (size.x * density).roundToInt()).toFloat(),
                (laidPx.y + moved.y + (size.y * density).roundToInt()).toFloat(),
            )
            val r = unshiftedRect(bounds, shift, density)
            if (measured != r) {
                measured = r
                measuredAt += frame
            }
        }
        return Run(piece, strip, measuredAt)
    }

    /** How far over where it is laid out a piece at the bottom draws itself (dp), as the toolbars do. */
    private val lift = 25f

    private val densities = listOf(1.5f, 1.75f, 2f, 2.25f, 2.5f, 2.625f, 3f, 3.5f)

    // where windows are left: whole dp, and the parts of a dp a drag or the room's edge leaves
    private val places = listOf(Offset(120f, 600f), Offset(312.37f, 641.81f), Offset(40.5f, 700.25f), Offset(0.33f, 733.4f), Offset(511.9f, 690.66f))

    @Test
    fun aWindowAtTheBottomStandsStillFrameAfterFrame() {
        var worst = 0
        for (d in densities) for (at in places) {
            // the Selection bar laid out at the bottom middle of a 1280 by 800 dp screen, 620 by 96 dp
            val laid = IntOffset(((1280f - 620f) / 2f * d).roundToInt(), ((800f - 96f) * d).roundToInt())
            val r = run(d, laid, Offset(620f, 96f), lift, 600) { at }
            // measured where it is laid out, then where it shows: then never again
            val anew = r.measuredAt.count { it >= 2 }
            worst = maxOf(worst, anew)
            assertEquals("measured anew at $d px a dp, at $at: frames ${r.measuredAt.take(12)}", 0, anew)
            val settled = r.piece.drop(2)
            assertEquals("drawn at $d px a dp, at $at: ${settled.distinct().take(6)}", 1, settled.distinct().size)
            assertEquals("strip at $d px a dp, at $at", 1, r.strip.drop(1).distinct().size)
            // and where the layout has it, to the pixel: the strip's top, and the piece under it
            assertTrue("strip top ${r.strip.last()} for ${at.y * d}", abs(r.strip.last() - at.y * d) <= 1f)
            assertTrue("piece left ${r.piece.last().x} for ${at.x * d}", abs(r.piece.last().x - at.x * d) <= 1f)
        }
        println("bottom window, 600 frames at ${densities.size} densities x ${places.size} places: most frames measured anew after settling $worst (was every frame)")
    }

    @Test
    fun movedByTheLayoutItSettlesAtOnceAndStaysPut() {
        // the room's bottom coming and going (the navigation bar, the keyboard) moves the window every 40 frames
        for (d in densities) {
            val laid = IntOffset(((1280f - 620f) / 2f * d).roundToInt(), ((800f - 96f) * d).roundToInt())
            val ys = listOf(641.81f, 600.3f, 688.07f, 641.81f)
            val r = run(d, laid, Offset(620f, 96f), lift, 160) { frame -> Offset(312.37f, ys[frame / 40]) }
            for (step in ys.indices) {
                val drawn = r.piece.subList(step * 40 + 2, step * 40 + 40).distinct()
                assertEquals("at $d px a dp, moved to ${ys[step]}: $drawn", 1, drawn.size)
                // laid out under its strip, [lift] lower than it shows
                assertTrue("at $d px a dp: ${drawn[0].y} for the piece under ${ys[step]}", abs(drawn[0].y - (ys[step] + 24f + lift) * d) <= 1f)
            }
            // measured on the way in; a move of the window alone doesn't change where it is laid out
            assertTrue("at $d px a dp: ${r.measuredAt}", r.measuredAt.all { it <= 1 })
        }
    }

    @Test
    fun inComposeItIsMeasuredOnceAndDrawnInOnePlace() {
        // a fraction of a pixel off whole ones: as a drag leaves a window at a density of 2.625
        val d = 2.625f
        val at = Offset(5.37f, 60.81f)
        var writes = 0
        val drawn = mutableListOf<IntOffset>()
        compose.mainClock.autoAdvance = false
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(d)) {
                var measured by remember { mutableStateOf<Rect?>(null) }
                val home = measured?.translate(0f, -lift)
                val shift = if (home != null) floatingShift(at.x, at.y, home) else Offset.Zero
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.matchParentSize().offset { shiftPixels(shift, d) }) {
                        Box(
                            Modifier.align(Alignment.BottomCenter).size(100.dp, 30.dp).onGloballyPositioned { c ->
                                val b = c.boundsInRoot()
                                drawn += IntOffset(b.left.roundToInt(), b.top.roundToInt())
                                val r = unshiftedRect(b, shift, d)
                                if (measured != r) {
                                    measured = r
                                    writes++
                                }
                            },
                        )
                    }
                }
            }
        }
        repeat(120) { compose.mainClock.advanceTimeByFrame() }
        compose.runOnIdle {}
        println("in Compose, 120 frames: measured $writes times, drawn at ${drawn.distinct()}")
        assertTrue("measured $writes times", writes <= 2)
        assertEquals("drawn at ${drawn.distinct()}", 2, drawn.distinct().size)
        // where the layout has it: under its strip ([lift] lower than it shows), to the pixel
        val last = drawn.last()
        assertTrue("$last for $at", abs(last.x - at.x * d) <= 1f && abs(last.y - (at.y + 24f + lift) * d) <= 1f)
    }
}
