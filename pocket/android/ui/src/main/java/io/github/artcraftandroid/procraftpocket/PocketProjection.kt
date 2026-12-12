package io.github.artcraftandroid.procraftpocket

import android.app.Presentation
import android.content.Context
import android.graphics.drawable.ColorDrawable
import android.hardware.display.DisplayManager
import android.os.Bundle
import android.util.Log
import android.view.Display
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.NativeWindows
import io.github.artcraftandroid.procraft.core.CanvasSession

/** The brush cursor where it shows: its centre (window pixels) and the stamp's radius there. */
data class BrushCursorAt(val x: Float, val y: Float, val radius: Float)

/** Under this radius (window pixels) the outline would hide under its own line: none shows. */
const val CURSOR_LEAST_RADIUS = 2f

/**
 * Where the brush cursor shows for a finger at (x, y) whose stroke lays a stamp [radius] across
 * (none: no stroke under way, as while the canvas is moved): nowhere while Brush cursor is off.
 */
fun brushCursorAt(on: Boolean, x: Float, y: Float, radius: Float?): BrushCursorAt? =
    if (!on || radius == null || !radius.isFinite() || radius < CURSOR_LEAST_RADIUS) null else BrushCursorAt(x, y, radius)

/**
 * The cursor's line, as measured: about 1 pt, drawn over the stroke by the canvas's own frames so
 * that each of its pixels is 1 - v² of the paint v under it (each channel): white over black,
 * near-black (#01060B) over white.
 */
object BrushCursorLine {
    val Width = 1.dp
}

/**
 * The brush's own outline ([shape]: loops of x, y pairs in brush diameters about its middle, as
 * the shared core traces it) placed under the finger at [at], [at]'s radius half a diameter, in
 * window pixels: each loop's points. None traced (the round tip): a circle of points.
 */
fun brushCursorLoops(at: BrushCursorAt, shape: List<List<Float>>): List<List<Offset>> {
    val d = at.radius * 2f
    val traced = shape.filter { it.size >= 6 }.map { loop -> loop.chunked(2).filter { it.size == 2 }.map { (x, y) -> Offset(at.x + x * d, at.y + y * d) } }
    if (traced.isNotEmpty()) return traced
    val n = 64
    return listOf(List(n) { i -> (2.0 * Math.PI * i / n).let { a -> Offset(at.x + at.radius * kotlin.math.cos(a).toFloat(), at.y + at.radius * kotlin.math.sin(a).toFloat()) } })
}

/**
 * The brush's outline under the finger at [at] as the shared core takes it to draw over the
 * canvas: each loop's x, y pairs, window pixels (none while no cursor shows).
 */
fun brushCursorOutline(at: BrushCursorAt?, shape: List<List<Float>>): List<List<Float>> =
    if (at == null) emptyList() else brushCursorLoops(at, shape).map { loop -> loop.flatMap { listOf(it.x, it.y) } }

/** The display Project canvas shows on: the first one meant for presenting, if any is connected. */
fun projectionDisplay(displays: DisplayManager): Display? = displays.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION).firstOrNull()

/**
 * Project canvas: while it is on and a second display is connected, [session]'s artwork alone
 * (no interface), fitted and centred on black, on that display; it comes and goes with the display.
 */
@Composable
fun ProjectCanvas(on: Boolean, session: CanvasSession) {
    val context = LocalContext.current
    val displays = remember { context.getSystemService(DisplayManager::class.java) }
    // a display connected or let go: looked for again
    var connected by remember { mutableIntStateOf(0) }
    DisposableEffect(displays) {
        val listener = object : DisplayManager.DisplayListener {
            override fun onDisplayAdded(displayId: Int) { connected++ }
            override fun onDisplayRemoved(displayId: Int) { connected++ }
            override fun onDisplayChanged(displayId: Int) = Unit
        }
        displays?.registerDisplayListener(listener, null)
        onDispose { displays?.unregisterDisplayListener(listener) }
    }
    DisposableEffect(on, session, connected) {
        val display = if (on) displays?.let(::projectionDisplay) else null
        val shown = display?.let { d ->
            runCatching { ProjectionScreen(context, d, session).also { it.show() } }
                .onFailure { Log.e("ProCraftPocket", "showing the canvas on the second display", it) }
                .getOrNull()
        }
        onDispose {
            shown?.let { runCatching { it.dismiss() } }
            runCatching { session.detachProjection() }
        }
    }
}

/** The second display's one full-screen surface the session draws the artwork into. */
private class ProjectionScreen(context: Context, display: Display, private val session: CanvasSession) : Presentation(context, display) {
    private var attached = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window?.setBackgroundDrawable(ColorDrawable(android.graphics.Color.BLACK))
        val view = SurfaceView(context)
        view.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) = Unit

            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                if (attached) {
                    session.resizeProjection(width.toUInt(), height.toUInt())
                    return
                }
                val id = NativeWindows.acquire(holder.surface)
                if (id == 0L) return
                attached = runCatching { session.attachProjection(id.toULong(), width.toUInt(), height.toUInt()) }
                    .onFailure { Log.e("ProCraftPocket", "attaching the second display", it) }.isSuccess
            }

            override fun surfaceDestroyed(holder: SurfaceHolder) {
                // returns once its thread has stopped drawing into the surface
                if (attached) session.detachProjection()
                attached = false
            }
        })
        setContentView(view)
    }
}
