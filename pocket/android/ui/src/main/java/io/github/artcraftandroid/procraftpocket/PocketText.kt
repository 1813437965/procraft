package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.TextInfo
import io.github.artcraftandroid.procraft.core.TextRunInfo
import io.github.artcraftandroid.procraft.core.TextSide
import io.github.artcraftandroid.procraft.core.TextStyleChange
import io.github.artcraftandroid.procraft.core.TextTypeface
import io.github.artcraftandroid.procraft.core.textIndexFromUtf16
import io.github.artcraftandroid.procraft.core.textIndexToUtf16
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * Text being edited on the canvas (Actions › Add › Add text, a text layer's Edit Text): its words
 * and look as the shared core keeps them, what the hidden field the keyboard types into holds, the
 * edit menu over the text and the Edit style sheet in the keyboard's place. The core lays the text
 * out and draws it; this forwards and reads back.
 */
class PocketTextEdit(private val scope: CoroutineScope, private val app: Application) {
    private var session: CanvasSession? = null

    /** The text as it stands; none while no text is edited. */
    var info by mutableStateOf<TextInfo?>(null)
        private set

    /** The hidden field: the words with the caret or the letters chosen. */
    var field by mutableStateOf(TextFieldValue(""))
        private set

    /** The look the sheet shows: the letters chosen's, or what is typed next at the caret. */
    var look by mutableStateOf<TextRunInfo?>(null)
        private set

    /** Edit style's sheet is open (the keyboard put away); pulled up to its taller height; its tab. */
    var styleOpen by mutableStateOf(false)
        private set
    var styleTall by mutableStateOf(false)
    var styleTab by mutableIntStateOf(0)

    /** The edit menu shows over the text, and which of its pages. */
    var menu by mutableStateOf(false)
    var menuPage by mutableIntStateOf(0)

    /** The keyboard is wanted (a touch on the text asks for it back). */
    var keyboard by mutableStateOf(true)

    /** The typefaces on offer, as the core lists them. */
    var families by mutableStateOf<List<TextTypeface>>(emptyList())
        private set

    /** Told when an edit has ended, its step made: the canvas is read again. */
    var ended: () -> Unit = {}

    /** The message bar. */
    var said: (String, String) -> Unit = { _, _ -> }

    private var beforeStyle: TextInfo? = null
    private var job: Job? = null
    private var generation = 0

    val editing: Boolean get() = info != null

    /** Editing [s]'s text [start] (begun in the core already), all of it chosen for typing over. */
    fun begin(s: CanvasSession, start: TextInfo, keyboard: Boolean = true) {
        session = s
        this.keyboard = keyboard
        info = start
        field = TextFieldValue(start.text, TextRange(0, start.text.length))
        styleOpen = false
        styleTall = false
        menu = false
        menuPage = 0
        if (families.isEmpty()) refreshFamilies()
        refreshLook()
        render()
    }

    /** The typefaces listed again (after a font is imported). */
    fun refreshFamilies() {
        families = pocketTypefaces(io.github.artcraftandroid.procraft.core.textTypefaces())
    }

    private fun chosen(v: TextFieldValue = field): Pair<UInt, UInt> =
        textIndexFromUtf16(v.text, v.selection.min.toUInt()) to textIndexFromUtf16(v.text, v.selection.max.toUInt())

    private fun refreshLook() {
        val (a, b) = chosen()
        look = session?.textLook(a, b)
    }

    /** The core's text again (a colour picked meanwhile takes the letters chosen): drawn again if it changed. */
    fun reread() {
        val s = session ?: return
        if (info == null) return
        val now = s.editingText()?.let(s::layerText) ?: return
        if (now != info) {
            info = now
            render()
        }
        refreshLook()
    }

    /** What the keyboard typed, or the caret moved: the text and its letters chosen follow. */
    fun changeField(v: TextFieldValue) {
        val before = field
        field = v
        if (v.text != info?.text) {
            change { it.copy(text = v.text) }
            menu = false
        }
        if (v.text != before.text || v.selection != before.selection) {
            val (a, b) = chosen(v)
            session?.textSelect(a, b)
            refreshLook()
        }
    }

    /** The whole text changed by [f]. */
    fun change(f: (TextInfo) -> TextInfo) {
        val now = info?.let(f) ?: return
        info = session?.setText(now) ?: now
        render()
    }

    /** The letters chosen (or what is typed next at the caret) restyled by [c]. */
    fun restyle(c: TextStyleChange) {
        val (a, b) = chosen()
        info = session?.textRestyle(a, b, c) ?: return
        render()
        refreshLook()
    }

    /** Drawn into its layer off the main thread, one drawing at a time (the latest asked for). */
    private fun render() {
        val s = session ?: return
        if (info == null) return
        val g = ++generation
        val before = job
        job = scope.launch {
            before?.join()
            if (g == generation) withContext(Dispatchers.Default) { s.drawTextIntoLayer() }
        }
    }

    /**
     * Ends the edit: [keep] makes it one undo step; otherwise the layer goes back as it was (new
     * text goes away). [then] runs once the core has ended it.
     */
    fun end(keep: Boolean, then: () -> Unit = {}) {
        val s = session ?: return
        if (info == null) return
        val last = job
        info = null
        styleOpen = false
        menu = false
        scope.launch {
            last?.join()
            s.textEnd(keep)
            ended()
            then()
        }
    }

    /**
     * An undo while editing, past the box's own width steps: the edit kept as its step (none when it
     * changed nothing) and that step undone, as the tablet does, so a text an undo took back to
     * editing leaves with the next undo, its own step undone (not edited again and again). Text left
     * empty just goes ([textUndoKeeps]): new, it makes no step and the undo would take an older one.
     */
    fun undo(undoStep: () -> Unit) {
        if (textUndoKeeps(info?.text)) end(true, undoStep) else end(false)
    }

    /**
     * [taps] quick taps at window pixel [at] (the view [m]): one puts the caret there, two choose
     * the word, three all of it. Two or three show the edit menu; one at the caret toggles it.
     */
    fun tap(at: Offset, taps: Int, m: List<Float>) {
        val s = session ?: return
        val p = windowToCanvas(at.x, at.y, m) ?: return
        val picked = s.textTap(p.x, p.y, taps.coerceAtLeast(1).toUInt()) ?: return
        val text = field.text
        val (a, b) = picked.map { textIndexToUtf16(text, it).toInt() }.takeIf { it.size == 2 } ?: return
        val same = field.selection == TextRange(a, b)
        changeField(TextFieldValue(text, TextRange(a, b)))
        menu = menuAfterTap(taps, same, menu)
        menuPage = 0
    }

    /** A drag inside the box from window pixel [from] to [to] moves the text. */
    fun move(from: Offset, to: Offset, m: List<Float>) {
        val a = windowToCanvas(from.x, from.y, m) ?: return
        val b = windowToCanvas(to.x, to.y, m) ?: return
        menu = false
        change { it.copy(x = it.x + b.x - a.x, y = it.y + b.y - a.y) }
    }

    fun sideAt(p: Offset, reach: Float): TextSide? = session?.textSideAt(p.x, p.y, reach)

    fun beginSide(side: TextSide, from: Offset): Boolean = session?.textSideBegin(side, from.x, from.y) == true

    fun dragSide(to: Offset) {
        info = session?.textSideDrag(to.x, to.y) ?: return
        menu = false
        render()
    }

    fun endSide() {
        session?.textSideEnd()
    }

    /** Undo (or redo) of a change to the box's width, still editing: false when there is none. */
    fun stepBox(undo: Boolean): Boolean {
        val s = session ?: return false
        if (info == null) return false
        (if (undo) s.textBoxUndo() else s.textBoxRedo()) ?: return false
        s.editingText()?.let(s::layerText)?.let { info = it }
        render()
        return true
    }

    /** Edit style: the sheet in the keyboard's place, Typeface first, its changes kept to cancel. */
    fun openStyle() {
        beforeStyle = info
        menu = false
        styleTab = 0
        styleTall = false
        styleOpen = true
    }

    /** The sheet's keyboard button: the keyboard back, the sheet's changes kept. */
    fun showKeyboard() {
        styleOpen = false
        keyboard = true
    }

    /** The sheet's Cancel: its changes go back (the words, place and width stay) and the edit ends. */
    fun cancelStyle() {
        beforeStyle?.let { b -> change { b.copy(text = it.text, x = it.x, y = it.y, width = it.width) } }
        end(true)
    }

    private val clipboard get() = app.getSystemService(android.content.ClipboardManager::class.java)

    /** Copies the letters chosen (all of them with none chosen); [cut] takes them out too. */
    fun copy(cut: Boolean) {
        val v = field
        val sel = if (v.selection.collapsed) TextRange(0, v.text.length) else v.selection
        val part = v.text.substring(sel.min, sel.max)
        menu = false
        if (part.isEmpty()) return
        if (runCatching { clipboard?.setPrimaryClip(android.content.ClipData.newPlainText("Text", part)) }.isFailure) return
        if (cut) changeField(TextFieldValue(v.text.removeRange(sel.min, sel.max), TextRange(sel.min)))
    }

    /** What was copied in place of the letters chosen. */
    fun paste() {
        menu = false
        val add = runCatching { clipboard?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(app)?.toString() }.getOrNull() ?: return
        val v = field
        changeField(TextFieldValue(v.text.replaceRange(v.selection.min, v.selection.max, add), TextRange(v.selection.min + add.length)))
    }

    fun selectAll() {
        menuPage = 0
        changeField(field.copy(selection = TextRange(0, field.text.length)))
    }

    /** Fonts picked in Import: kept by the core and offered; the letters chosen take the first. */
    fun importFonts(uris: List<Uri>) {
        scope.launch {
            val got = withContext(Dispatchers.IO) {
                uris.mapNotNull { uri ->
                    runCatching {
                        val name = providedName(app, uri) ?: "Font.ttf"
                        val bytes = app.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return@runCatching null
                        io.github.artcraftandroid.procraft.core.importTextFont(bytes, name)?.family
                    }.getOrNull()
                }
            }
            refreshFamilies()
            val family = got.firstOrNull()
            if (family == null) {
                said("Import", "this font can't be read")
                return@launch
            }
            if (info != null) restyle(TextStyleChange.Font(family))
        }
    }

    /** The canvas's dots per inch (points shown on the sheet). */
    fun dpi(): Float = session?.info()?.dpi?.takeIf { it.isFinite() && it >= 1f } ?: 132f
}

/** Of the core's typefaces, those Pocket draws in (the tablet's bundled face is not on the phone). */
fun pocketTypefaces(all: List<TextTypeface>): List<TextTypeface> = all.filter { it.family != "inter" }

/** Whether the edit menu shows after [taps] on the text: two or three show it; one at the same place toggles it, elsewhere hides it. */
fun menuAfterTap(taps: Int, samePlace: Boolean, shown: Boolean): Boolean = if (taps >= 2) true else samePlace && !shown

/**
 * How many taps in a row a tap pressed at [downAt] (ms) at [at] makes after [before] of them, the
 * last let go at [lastUp] at [lastAt]: one more within [timeout] ms and [reach] pixels, else one.
 */
fun tapsInRow(before: Int, lastUp: Long, lastAt: Offset, downAt: Long, at: Offset, timeout: Long, reach: Float): Int =
    if (before in 1..2 && downAt - lastUp in 0..timeout && (at - lastAt).getDistance() <= reach) before + 1 else 1

/** Window pixel ([x], [y]) on the canvas, through the view [m] (`[a, b, c, d, e, f]`); none for a view that flattens it. */
fun windowToCanvas(x: Float, y: Float, m: List<Float>): Offset? {
    if (m.size < 6) return null
    val det = m[0] * m[3] - m[1] * m[2]
    if (kotlin.math.abs(det) < 1e-12f) return null
    val (dx, dy) = x - m[4] to y - m[5]
    return Offset((m[3] * dx - m[2] * dy) / det, (m[0] * dy - m[1] * dx) / det)
}

/**
 * Add text zooms the canvas out to this share of its fitted size, as the phone does: a square
 * canvas fitted 390 points across shows 246.7 across (measured x 72-318.7, y 298.3-545), its
 * middle on the screen's.
 */
const val TEXT_ZOOM_SHARE = 246.7f / 390f

/** New text's box stands with its middle this many points above the canvas's top (measured 10.6). */
const val NEW_TEXT_ABOVE = 10.6f

/**
 * New text's top on the canvas as the phone places it with the canvas zoomed out: its box ([tall]
 * high) with its middle [NEW_TEXT_ABOVE] points above the canvas's top on the view [m] it settles
 * to, [density] window pixels a point. None for a view that isn't one.
 */
fun newTextAbove(m: List<Float>, density: Float, tall: Float): Float? {
    if (m.size < 6) return null
    val shown = kotlin.math.hypot(m[0], m[1])
    if (shown < 1e-6f) return null
    return -NEW_TEXT_ABOVE * density / shown - tall / 2f
}

/** The smallest upright window rectangle around the canvas box [box] (`[left, top, width, height]`) through the view [m]. */
fun windowBox(box: List<Float>, m: List<Float>): Rect? {
    if (box.size < 4 || m.size < 6) return null
    val (l, t, w, h) = box
    val corners = listOf(Offset(l, t), Offset(l + w, t), Offset(l + w, t + h), Offset(l, t + h)).map { canvasToWindow(it.x, it.y, m) }
    return Rect(corners.minOf { it.x }, corners.minOf { it.y }, corners.maxOf { it.x }, corners.maxOf { it.y })
}

/**
 * The Design tab's ranges, as measured on the phone: Size from 1 pt to 1000 pixels along a curve
 * (its default 183.3 pt sat at 0.6085 of the way on a 132-dpi canvas: the travel to the power
 * 2.2), Kerning and Tracking ±500%, Leading and Baseline ±500 pixels (each end a whole point:
 * "545pt", "-273pt" at 132 dpi), Opacity 0 to 100%.
 */
object TextRanges {
    const val SIZE_MOST_PX = 1000f
    const val SIZE_CURVE = 2.2f
    /** Kerning's and Tracking's most either way, in sizes (500%). */
    const val SPACING_MOST = 5f
    /** Leading's and Baseline's most either way, pixels, before it is made whole points. */
    const val OFFSET_MOST_PX = 500f

    /** [px] to the nearest whole point at [dpi], back in pixels (as it is at 72 dpi with no dpi). */
    private fun wholePoints(px: Float, dpi: Float): Float {
        if (!dpi.isFinite() || dpi <= 0f) return px
        return (px * 72f / dpi).roundToInt().coerceAtLeast(1) * dpi / 72f
    }

    /** Leading's and Baseline's most either way, pixels: 500 pixels to the whole point (273 pt at 132 dpi). */
    fun offsetMost(dpi: Float): Float = wholePoints(OFFSET_MOST_PX, dpi)

    /** An offset of [px] pixels as the core keeps it, a fraction of the [size]; 0 for no size. */
    fun offsetInSizes(px: Float, size: Float): Float = if (size.isFinite() && size > 0f && px.isFinite()) px / size else 0f

    /** The most size, pixels: a thousand pixels to the nearest whole point at [dpi] (545 pt at 132 dpi, read "545pt"). */
    fun sizeMost(dpi: Float): Float = wholePoints(SIZE_MOST_PX, dpi)

    /** The least size, pixels: one point at [dpi]. */
    fun sizeLeast(dpi: Float): Float = (dpi / 72f).coerceAtMost(sizeMost(dpi))

    /** The size (pixels) at [v] (0..1) along the slider on a [dpi] canvas. */
    fun sizeAt(v: Float, dpi: Float): Float {
        val least = sizeLeast(dpi)
        return least + (sizeMost(dpi) - least) * v.coerceIn(0f, 1f).pow(SIZE_CURVE)
    }

    /** Where size [px] sits along the slider (0..1). */
    fun sizePlace(px: Float, dpi: Float): Float {
        val least = sizeLeast(dpi)
        val most = sizeMost(dpi)
        if (!px.isFinite() || most <= least) return 0f
        return ((px - least) / (most - least)).coerceIn(0f, 1f).pow(1f / SIZE_CURVE)
    }

    /** A two-way slider's value (−[most]..[most]) at [v] (0..1), and back. */
    fun bothAt(v: Float, most: Float): Float = (v.coerceIn(0f, 1f) * 2f - 1f) * most
    fun bothPlace(value: Float, most: Float): Float = if (value.isFinite() && most > 0f) ((value / most + 1f) / 2f).coerceIn(0f, 1f) else 0.5f
}

/** Points shown with at most one decimal, none when whole: "183.3pt", "1pt". */
fun pointsText(points: Float): String {
    if (!points.isFinite()) return "0pt"
    val tenths = (points * 10f).roundToInt()
    return if (tenths % 10 == 0) "${tenths / 10}pt" else "%.1fpt".format(java.util.Locale.ROOT, tenths / 10f)
}

/** A percentage with one decimal: "0.0%", "-100.0%". */
fun percentOne(value: Float): String = if (value.isFinite()) "%.1f%%".format(java.util.Locale.ROOT, value * 100f) else "0.0%"

/** Whole points: "0pt", "-273pt". */
fun wholePointsText(points: Float): String = "${if (points.isFinite()) points.roundToInt() else 0}pt"

/** The Edit style sheet's sizes, as measured (390-pt phone; x from the sheet's left, y from its top). */
object TextSheetSize {
    val Inset = 8.dp
    /** Its height above its foot: at Half screen, and pulled up (the card's drawn edge; its shadow reaches above). */
    val HalfTall = 311.dp
    val FullTall = 522.dp
    /** The grabber's bar's top, and its bar. */
    val GrabberTop = 4.5.dp
    val ButtonTop = 15.dp
    val Button = 43.dp
    /** The top row's glyphs, each sized to its measured ink: Cancel's cross 13.7, the keyboard 23.7 wide, Import 16 x 21, Done's tick 16 wide. */
    val CancelGlyph = 24.dp
    val KeyboardGlyph = 44.dp
    val ImportGlyph = 57.dp
    val DoneGlyph = 41.dp
    val Margin = 15.dp
    /** Done's left from the sheet's right; Import's and the keyboard's left 54 and 107 left of it. */
    val DoneFromRight = 58.dp
    val ImportStep = 54.dp
    val KeyboardStep = 107.dp
    val SegmentTop = 80.dp
    val SegmentTall = 32.dp
    val ContentTop = 118.5.dp
    val StyleListWidth = 130.dp
    val ListRow = 40.4.dp
    val ListPill = 28.dp
    val ListTextX = 11.dp
    val ListTop = 5.dp
    val DesignCardTall = 350.dp
    val DesignFirstRow = 11.dp
    val DesignPitch = 55.6.dp
    val DesignLabelX = 33.7.dp
    val DesignValueRight = 38.3.dp
    val DesignTrackX = 33.7.dp
    val DesignTrackRight = 33.dp
    val DesignTrackY = 37.dp
    val DesignThumbInset = 4.3.dp
    val ThumbWidth = 17.dp
    val ThumbTall = 12.dp

    /**
     * Dragged, the thumb grows into a white capsule 32.7 × 20.3 on the bar (c16: x 135-167.7, y 682-702.3)
     * in a soft shadow, black 38% at its edge falling off as (1 - t)² over 4.7, 0.1 lower (fitted to 20
     * readings above and below it against the card's 231, within 0.4%).
     */
    val DragThumbWidth = 32.7.dp
    val DragThumbTall = 20.3.dp
    const val DRAG_SHADOW = 0.38f
    const val DRAG_SHADOW_LAYERS = 8
    val DragShadowFall = 4.7.dp
    val DragShadowDrop = 0.1.dp
    val AttrInset = 11.dp
    val AlignTop = 10.dp
    val AlignTall = 42.dp
    val ToggleTop = 63.5.dp
    val ToggleTall = 35.dp
    val ToggleGap = 7.dp
    /** Attributes' glyphs, sized to the measured ink: the alignments 19 x 16.7, Underline 16.7 tall, Text Outline 17, vertical 21.7 tall. */
    val AlignGlyph = 32.dp
    val UnderlineGlyph = 44.dp
    val OutlineGlyph = 38.dp
    val VerticalGlyph = 40.dp
    val UppercaseMiddle = 129.dp
    val UppercaseX = 13.dp
    val AttrCardTall = 153.dp
}

/** Where the sheet stands upright on a [width] × [height] screen whose foot keeps [buttons] (a bar of buttons, or none). */
data class TextSheetFrame(val x: Dp, val top: Dp, val width: Dp, val height: Dp)

fun textSheetFrame(width: Dp, height: Dp, buttons: Dp, tall: Boolean, safeTop: Dp = 0.dp): TextSheetFrame {
    val s = TextSheetSize
    val foot = height - buttons - s.Inset
    val top = (foot - if (tall) s.FullTall else s.HalfTall).coerceAtLeast(safeTop)
    return TextSheetFrame(s.Inset, top, width - s.Inset * 2, foot - top)
}

/** The top row's buttons, x from the sheet's left on a [sheetWidth]-wide sheet: Cancel, Show Keyboard, Import, Done. */
fun textSheetButtons(sheetWidth: Dp): List<Dp> {
    val s = TextSheetSize
    val done = sheetWidth - s.DoneFromRight
    return listOf(s.Margin, done - s.KeyboardStep, done - s.ImportStep, done)
}

/** The Typeface tab's two lists' widths on a [sheetWidth]-wide sheet: the families (wider phones widen it), then the styles. */
fun typefaceListWidths(sheetWidth: Dp): Pair<Dp, Dp> {
    val s = TextSheetSize
    return (sheetWidth - s.Margin * 2 - s.StyleListWidth) to s.StyleListWidth
}

/** Attributes' three toggles' width on a [sheetWidth]-wide sheet (103 on the measured phone). */
fun textToggleWidth(sheetWidth: Dp): Dp {
    val s = TextSheetSize
    return (sheetWidth - s.Margin * 2 - s.AttrInset * 2 - s.ToggleGap * 2) / 3
}

/** The edit menu's items (Edit style, Cut, Copy, Paste) and their pitch, as measured (each its words and 16 either side). */
val TEXT_MENU_ITEMS = listOf("Edit style", "Cut", "Copy", "Paste")
val TEXT_MENU_WIDTHS = listOf(95.dp, 56.dp, 68.dp, 68.dp)

/** The edit menu's height, the padding at its ends, its forward disc and how far above the text's box it stands. */
object TextMenuSize {
    val Tall = 44.dp
    val Pad = 4.dp
    val Forward = 37.dp
    val Lift = 6.dp
    val Edge = 8.dp
    /** Its words' size (ink of "Edit style" 60 x 13.3 as measured). */
    val Font = 15.sp
}

/** Whether an undo while editing text [text] keeps the edit to undo it as a step (not when empty). */
fun textUndoKeeps(text: String?): Boolean = !text.isNullOrBlank()

/**
 * The hidden field the keyboard types into. The window pans to show its caret (the soft input
 * pans): a caret line taller than the field, scrolled to its foot, reached above the field and
 * under the status bar, and the whole screen slid down by the difference (30 px with the 14 sp
 * default, at a word's end). With [Font] this small, the caret's line (about 1.2 of the font, at
 * most twice that with the largest font scale) stays inside the field's [Tall], under the bar.
 */
object HiddenFieldSize {
    val Tall = 4.dp
    val Font = 1.sp
    /** The line a font this size takes at the largest font scale (2) and a generous line height (1.5). */
    val LineMost = 3.dp
}

/**
 * The handles at the chosen letters' ends, as measured (shot 63): a bar 2.7 wide and 9 long inside
 * the letters' line from its top (the first) or its foot (the last), and a dot 4.8 round just
 * outside it, touching the line's edge.
 */
object TextHandleSize {
    val Bar = 9.dp
    val Width = 2.7.dp
    val Dot = 4.8.dp
}

/**
 * A handle on the caret line from [top] to [bottom] (window pixels, the line turned as the view
 * turns it): its bar's two ends and its dot's middle, at the line's top for the [first] end of the
 * chosen letters, at its foot for the last; [bar] long at most (the line's length if shorter), the
 * dot [dot] round beyond the line's end.
 */
fun handleAt(top: Offset, bottom: Offset, first: Boolean, bar: Float, dot: Float): Triple<Offset, Offset, Offset> {
    val along = bottom - top
    val length = along.getDistance()
    val unit = if (length > 0f && length.isFinite()) along / length else Offset(0f, 1f)
    val reach = bar.coerceAtMost(length.takeIf { it.isFinite() } ?: 0f).coerceAtLeast(0f)
    return if (first) Triple(top, top + unit * reach, top - unit * dot) else Triple(bottom - unit * reach, bottom, bottom + unit * dot)
}

/** The edit menu's width: its items, then the forward disc, 4 in at each end (332 as measured). */
fun textMenuWidth(): Dp = TEXT_MENU_WIDTHS.fold(0.dp) { a, b -> a + b } + TextMenuSize.Forward + TextMenuSize.Pad * 2

/**
 * Where the edit menu's top left stands for a text box [box] (window, dp) on a [screenWidth]-wide
 * screen whose top [safeTop] is the status bar's: centred over the box, above it, or below it when
 * there is no room above, kept on the screen.
 */
fun textMenuOrigin(box: Rect, screenWidth: Dp, safeTop: Dp): Pair<Dp, Dp> {
    val s = TextMenuSize
    val w = textMenuWidth()
    val x = ((box.left + box.right) / 2f).dp - w / 2
    val above = box.top.dp - s.Lift - s.Tall
    val y = if (above >= safeTop + s.Edge) above else box.bottom.dp + s.Lift
    return x.coerceIn(s.Edge, (screenWidth - w - s.Edge).coerceAtLeast(s.Edge)) to y
}

/** A Design row's thumb [grow]n from rest (0: 17 × 12) to dragged (1: the 32.7 × 20.3 capsule). */
fun designThumbSize(grow: Float): Pair<Dp, Dp> {
    val s = TextSheetSize
    val g = grow.coerceIn(0f, 1f)
    return (s.ThumbWidth + (s.DragThumbWidth - s.ThumbWidth) * g) to (s.ThumbTall + (s.DragThumbTall - s.ThumbTall) * g)
}
