package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.AppLog
import io.github.artcraftandroid.procraft.ui.CanvasSpace
import android.app.Application
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.gallery.Artwork
import io.github.artcraftandroid.procraft.gallery.ArtworkStore
import io.github.artcraftandroid.procraft.gallery.CanvasPreset
import io.github.artcraftandroid.procraft.core.BackgroundInfo
import io.github.artcraftandroid.procraft.core.BlendModeInfo
import io.github.artcraftandroid.procraft.ui.GradientPreset
import io.github.artcraftandroid.procraft.core.BrushInfo
import io.github.artcraftandroid.procraft.core.BrushSetInfo
import io.github.artcraftandroid.procraft.core.RecentBrush
import io.github.artcraftandroid.procraft.core.outlineEdges
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.ColourModel
import io.github.artcraftandroid.procraft.core.ColourPlace
import io.github.artcraftandroid.procraft.core.colourModelKey
import io.github.artcraftandroid.procraft.core.colourModelOfKey
import io.github.artcraftandroid.procraft.core.ModelFile
import io.github.artcraftandroid.procraft.core.SourceKind
import io.github.artcraftandroid.procraft.core.ChromaticKind
import io.github.artcraftandroid.procraft.core.PerspectiveKind
import io.github.artcraftandroid.procraft.core.GlitchKind
import io.github.artcraftandroid.procraft.core.GuideInfo
import io.github.artcraftandroid.procraft.core.KeyShortcut
import io.github.artcraftandroid.procraft.core.ModeButton
import io.github.artcraftandroid.procraft.core.Modes
import io.github.artcraftandroid.procraft.core.modeSwitch
import io.github.artcraftandroid.procraft.core.modeSwitchDeselects
import io.github.artcraftandroid.procraft.core.GuideType
import io.github.artcraftandroid.procraft.core.GuideUnit
import io.github.artcraftandroid.procraft.core.SymmetryType
import io.github.artcraftandroid.procraft.core.HalftoneKind
import io.github.artcraftandroid.procraft.core.NoiseKind
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.GesturePurpose
import io.github.artcraftandroid.procraft.core.QuickAction
import io.github.artcraftandroid.procraft.core.QuickShapeInfo
import io.github.artcraftandroid.procraft.core.QuickShapeKind
import io.github.artcraftandroid.procraft.core.Trigger
import io.github.artcraftandroid.procraft.core.GuideSettings
import io.github.artcraftandroid.procraft.core.Interpolation
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.TextAlignment
import io.github.artcraftandroid.procraft.core.TextInfo
import io.github.artcraftandroid.procraft.core.TextRunInfo
import io.github.artcraftandroid.procraft.core.TextSide
import io.github.artcraftandroid.procraft.core.TextStyleChange
import io.github.artcraftandroid.procraft.core.textIndexFromUtf16
import io.github.artcraftandroid.procraft.core.textIndexToUtf16
import io.github.artcraftandroid.procraft.core.LayerType
import io.github.artcraftandroid.procraft.core.MobileException
import io.github.artcraftandroid.procraft.core.SelectionDisplay
import io.github.artcraftandroid.procraft.core.SelectionJoin
import io.github.artcraftandroid.procraft.core.SwipeAdjustment
import io.github.artcraftandroid.procraft.core.LiquifyBrush
import io.github.artcraftandroid.procraft.core.LiquifyKind
import io.github.artcraftandroid.procraft.core.ToolKind
import io.github.artcraftandroid.procraft.core.TransformAction
import io.github.artcraftandroid.procraft.core.TransformBox
import io.github.artcraftandroid.procraft.core.TransformHandle
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.gallery.PALETTE_SLOTS
import io.github.artcraftandroid.procraft.gallery.Palette
import io.github.artcraftandroid.procraft.core.blendModes
import io.github.artcraftandroid.procraft.core.brushBlendModes
import io.github.artcraftandroid.procraft.core.grainBlendModes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlin.math.abs
import kotlin.math.roundToInt
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.input.TextFieldValue
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer

/** Which panel is open over the canvas. */
private const val TAG = "ProCraft"

/** [CanvasViewModel.shownSet] while the library shows the Recent set. */
const val RECENT_SET = -1

/** Where the set at place [set] is once the set at [from] has moved to place [to]. */
/** How near (dp) a bar moved by Edit layout snaps, at least: to an edge, to turn against it. */
private const val EDIT_SNAP = 16f

internal fun placeAfterSetMove(set: Int, from: Int, to: Int): Int = when (set) {
    from -> to
    in (from + 1)..to -> set - 1
    in to until from -> set + 1
    else -> set
}

/**
 * The sample strokes held by place ("set-index", [order]: the oldest kept first) as brushes dropped
 * in the library moved them, by the core's [changes] (from a place to a place; a copy from its
 * original's place to its own): which stroke goes to which place, in the order they were kept (each
 * copy just after its original). A stroke no change names isn't held; nothing is drawn again.
 */
/**
 * Back in the gallery from an artwork: [list] lists it at once, the artwork just [saved] showing as saved (one new in a
 * cell of its own), while [tidy] lets the artwork's canvas go and makes what it recorded a video. The list waited on
 * those: most of a second after the gallery showed, and more after a long time-lapse.
 */
internal suspend fun backInGallery(saved: Boolean, list: suspend () -> Unit, tidy: suspend () -> Unit) = kotlinx.coroutines.coroutineScope {
    if (saved) launch { list() }
    tidy()
}

/**
 * Of the library's sample strokes [kept] (by row, each with the look it was drawn for), those to let go as another artwork
 * opens: those whose row's brush shows otherwise now ([now]: none for one a plugin's engine draws, or a place gone). The
 * rest show at once in its library, none asked of the core again.
 */
internal fun previewsLookingOtherwise(kept: Map<String, ULong?>, now: Map<String, ULong?>): Set<String> =
    kept.filter { (key, look) -> look == null || now[key] != look }.keys

/** How many of the library's sample strokes are asked of the core at once: those a set's first screen of rows shows fill in together. */
internal const val PREVIEWS_AT_ONCE = 3

internal fun previewsAfterDrop(order: List<String>, changes: List<Pair<String, String>>): List<Pair<String, String>> {
    val rank = order.withIndex().associate { it.value to it.index }
    return changes.filter { it.first in rank }.sortedBy { rank.getValue(it.first) }
}

/**
 * Whether a touch at [at] leaves a slider's panel up: on the side bar ([bar]) or the panel beside
 * it ([panel]), which reaches past the bar. Anywhere else the panel goes, and the touch goes on to
 * do what it does there (a stroke on the canvas is drawn).
 */
internal fun sliderPanelKeeps(at: androidx.compose.ui.geometry.Offset, bar: androidx.compose.ui.geometry.Rect, panel: androidx.compose.ui.geometry.Rect): Boolean =
    bar.contains(at) || panel.contains(at)

/** Whether [b] is the brush in use ([current]): the one the library shows highlighted, and opens in the studio when tapped. */
internal fun isBrushInUse(b: BrushInfo, current: BrushInfo?): Boolean = current != null && current.set == b.set && current.index == b.index

enum class Panel { NONE, LAYERS, COLOR, BRUSHES, ACTIONS, ADJUSTMENTS }

/**
 * The eyedropper while it is open: the window point (pixels), what is shown around it, the colour it would pick, and
 * how far above the point its loupe is centred (dp: none for a pen, so its middle is under the tip).
 */
class PickState(val x: Float, val y: Float, val image: ImageBitmap?, val rgb: Int?, val fromReference: Boolean = false, val lift: Float = LOUPE_LIFT_DP)

/** How far above a finger the eyedropper's loupe is centred (dp), clear of it. */
const val LOUPE_LIFT_DP = 40f

/** How far above the point a [pen]'s eyedropper loupe is centred, or a finger's (dp). */
fun loupeLift(pen: Boolean) = if (pen) 0f else LOUPE_LIFT_DP

/** The colour panel's ways of choosing a colour. */
enum class ColorMode { DISC, CLASSIC, HARMONY, VALUE, PALETTES }

/** Companion colours in the harmony mode, as hue turns (degrees) from the chosen colour. */
enum class HarmonyKind(val label: String, val turns: List<Float>) {
    COMPLEMENTARY("Complementary", listOf(180f)),
    SPLIT_COMPLEMENTARY("Split Complementary", listOf(150f, 210f)),
    ANALOGOUS("Analogous", listOf(30f, -30f)),
    TRIADIC("Triadic", listOf(120f, 240f)),
    TETRADIC("Tetradic", listOf(90f, 180f, 270f)),
}

/** The gallery of artworks, or one artwork open on the canvas. */
enum class Screen { GALLERY, CANVAS }

/** A popover over the transform toolbar. */
enum class TransformPopup { NONE, SNAPPING, INTERPOLATION }

/** The selection tool's ways of making a selection. */
enum class SelectionKind(val label: String) { AUTOMATIC("Automatic"), FREEHAND("Freehand"), RECTANGLE("Rectangle"), ELLIPSE("Ellipse") }

/** A popover over the selection toolbar. */
enum class SelectionPopup { NONE, FEATHER, SAVED }

/**
 * A brush ([single]) or a brush set called [name] as a file it is shared in: its letters and
 * digits, in any script, its spaces, `_` and `-` (anything else a file name may not hold made `_`).
 */
internal fun brushFileName(name: String, single: Boolean): String {
    val kept = name.map { if (it.isLetterOrDigit() || it in " _-") it else '_' }.joinToString("").trim()
    val base = kept.ifEmpty { if (single) "Brush" else "Brush Set" }
    return base + if (single) ".${CanvasViewModel.BRUSH_EXTENSION}" else ".${CanvasViewModel.BRUSH_SET_EXTENSION}"
}

/**
 * The file another app's brushes from a file called [name] wait in for a canvas to open: [stamp]
 * (to keep them in order), `-`, then the name's letters and digits in any script, its spaces, `_`,
 * `-` and `.` (anything else made `_`). Read again by that name, its ending still says what the
 * file is, to the brush engines plugins bring (a Krita bundle or preset) as when it came.
 */
internal fun pendingBrushFileName(stamp: Long, name: String): String {
    val kept = name.map { if (it.isLetterOrDigit() || it in " _-.") it else '_' }.joinToString("").trim()
    return "$stamp-${kept.ifEmpty { "Imported" }}"
}

/**
 * What the name of a brush file waiting for a canvas begins with while it is read (a waiting
 * file's own name begins with its stamp, never with this): one still so named when the next
 * canvas opens closed the app as it was read (out of memory, say).
 */
internal const val PENDING_BRUSH_READING = "reading-"

/**
 * The next brush file waiting in [dir] for a canvas (see [pendingBrushFileName]), marked as being
 * read ([PENDING_BRUSH_READING]) before it is, so that one which closes the app as it is read isn't
 * read again at every canvas opened after (see [dropUnreadPendingBrushFiles]): the file as it is
 * now called, and its own name. None if none is waiting; one that can't be marked is let go (none
 * if it can't be).
 */
internal fun takePendingBrushFile(dir: File): Pair<File, String>? {
    while (true) {
        val f = dir.listFiles()?.filter { !it.name.startsWith(PENDING_BRUSH_READING) }?.minByOrNull { it.name } ?: return null
        val marked = File(dir, PENDING_BRUSH_READING + f.name)
        if (f.renameTo(marked)) return marked to f.name
        if (!f.delete()) return null
    }
}

/** A brush file [takePendingBrushFile] took from its folder put back under its own [name], to wait for the next canvas. */
internal fun putBackPendingBrushFile(marked: File, name: String) = marked.renameTo(File(marked.parentFile, name))

/**
 * Lets go of the brush files in [dir] left marked as being read (see [takePendingBrushFile]): each
 * closed the app as it was read. How many there were.
 */
internal fun dropUnreadPendingBrushFiles(dir: File): Int =
    dir.listFiles()?.filter { it.name.startsWith(PENDING_BRUSH_READING) }?.count { it.delete() || !it.exists() } ?: 0

/** A clip of a picture: one of the kinds of thing it says it holds is an image. */
private fun isPicture(kinds: android.content.ClipDescription) = (0 until kinds.mimeTypeCount).any { kinds.getMimeType(it).startsWith("image/") }

/** The gallery, the open artwork and the state of the controls around it; outlives configuration changes. */
class CanvasViewModel(app: Application) : AndroidViewModel(app) {
    // (read on the fill's thread too)
    @Volatile
    var session: CanvasSession? = null
        private set

    /** Frosted panels open over the canvas, for the engine to blur what is behind them. */
    val backdrops = io.github.artcraftandroid.procraft.ui.Backdrops { regions, windows -> session?.setGlass(regions, windows) }

    var screen by mutableStateOf(Screen.GALLERY)
        private set

    /**
     * Whether the app's window is in wide colour: only while the open canvas shows in it (a Display
     * P3, CMYK or imported-profile canvas, Wide Color on), so its window and the canvas's surface
     * always agree. MainActivity follows.
     */
    var wideColorWindow by mutableStateOf(false)
        private set

    val store = ArtworkStore(File(app.filesDir, "artworks"))
    var artworks by mutableStateOf<List<Artwork>>(emptyList())
        private set

    /** What the gallery shows: artworks and stacks (in the stack open, only its artworks). */
    var galleryEntries by mutableStateOf<List<io.github.artcraftandroid.procraft.gallery.GalleryEntry>>(emptyList())
        private set

    /** The stack open in the gallery, if any. */
    var openStack by mutableStateOf<io.github.artcraftandroid.procraft.gallery.Stack?>(null)
        private set

    /** Bumped when artworks are saved, so thumbnails reload. */
    var galleryVersion by mutableStateOf(0)
        private set
    var opening by mutableStateOf(false)
        private set

    /**
     * An artwork picked whose opening ended the app last time, and what was to follow its opening:
     * asked about before it opens again; with how that run ended as far as Android kept it ([end]):
     * short of memory the question says so rather than ask for the log, crashed it says it crashed.
     */
    data class OpeningEndedApp(
        val artwork: Artwork,
        val then: (() -> Unit)?,
        val end: io.github.artcraftandroid.procraft.core.RunEnd = io.github.artcraftandroid.procraft.core.RunEnd.UNKNOWN,
    )

    /** The artwork picked whose opening ended the app last time, while the gallery asks whether to open it anyway. */
    var openingEndedApp by mutableStateOf<OpeningEndedApp?>(null)
    private var messageText by mutableStateOf<String?>(null)

    /**
     * How many messages have been given: work that tells why it couldn't be done shows here even
     * once its message has been shown and cleared, or when it repeats the one still showing.
     */
    private var messagesGiven = 0

    /** A passing message to show; each one given is counted (see [messagesGiven]). */
    var message: String?
        get() = messageText
        set(text) {
            if (text != null) messagesGiven++
            messageText = text
        }
    private var artworkDir: File? = null

    /** A save failed and was told of: the next failure isn't, until one succeeds again. */
    private var saveFailing = false

    /**
     * What a save came to, told when it failed (the first time since one last succeeded: autosave
     * would say it again each time); false (nothing saved, nothing wrong) says nothing.
     */
    private suspend fun told(result: Result<Boolean>) {
        val e = result.exceptionOrNull()
        withContext(Dispatchers.Main) {
            when {
                e == null -> if (result.getOrDefault(false)) saveFailing = false
                !saveFailing -> {
                    saveFailing = true
                    // the storage full is told once, by whichever meets it first (a save, the time-lapse)
                    io.github.artcraftandroid.procraft.core.saveFailureToTell(e.message.orEmpty())?.let { message = it }
                }
            }
        }
    }

    var tool by mutableStateOf(ToolKind.PAINT)
        private set
    var size by mutableFloatStateOf(0f)
        private set
    var opacity by mutableFloatStateOf(1f)
        private set

    /** The paint colour as hue (0..1), saturation and brightness. */
    var hue by mutableFloatStateOf(DEFAULT_HUE)
        private set
    var saturation by mutableFloatStateOf(1f)
        private set
    var brightness by mutableFloatStateOf(1f)
        private set

    private var secondaryState by mutableStateOf(0xFFFFFF)

    /**
     * The second colour (0xRRGGBB), beside the current one in the colour panel: swapped with it,
     * and mixed in by brushes whose colour dynamics say so. Kept for the next start with the others.
     */
    var secondaryRgb: Int
        get() = secondaryState
        private set(v) {
            secondaryState = v
            pushSecondary()
            keptColours.keepSecond(keptOfSecond(v))
        }

    private fun pushSecondary() {
        val c = secondaryState
        session?.setSecondaryColor(((c shr 16) and 0xFF) / 255f, ((c shr 8) and 0xFF) / 255f, (c and 0xFF) / 255f)
    }

    /**
     * The colour history, kept by the shared core across artworks and, in its file, from one run of
     * the app to the next: each canvas's paint strokes add to it.
     */
    private val colourHistory = io.github.artcraftandroid.procraft.core.ColourHistory.open(File(app.filesDir, "colour-history.json").path)

    /** Colours painted with recently (0xRRGGBB), newest first, as the shared core keeps them. */
    var history by mutableStateOf(colourHistory.colours().map { it.toInt() })
        private set

    /** Whether the size and opacity side bar shows. */
    var showSideBar by mutableStateOf(true)

    private val interfacePrefs = app.getSharedPreferences("interface", android.content.Context.MODE_PRIVATE)

    /** Whether a mask is current, the colour then the one masks paint with. */
    private var onMask = false

    /**
     * The colour not in use (hue, saturation, brightness): masks' (black at first) while a layer
     * of another kind is current, the brush colour while a mask is.
     */
    private var otherColour = floatArrayOf(0f, 0f, 0f)

    /**
     * The brush colour, the masks' and the second colour, kept by the shared core in their file as
     * each changes, so the next start finds them however this run ends (a force-stop or a kill runs
     * no onStop). One store with the phone interface's: a switch between them keeps the colours.
     */
    private val keptColours = io.github.artcraftandroid.procraft.core.KeptColours.shared(File(app.filesDir, "colour").path)

    init {
        // the colours earlier versions kept in the preferences (as the app went into the background), once
        if (!keptColours.wasKept() && interfacePrefs.contains(KEPT_HUE)) {
            val brush = listOf(KEPT_HUE, KEPT_SATURATION, KEPT_BRIGHTNESS).zip(listOf(DEFAULT_HUE, 1f, 1f)).map { (key, first) -> interfacePrefs.getFloat(key, first) }
            val mask = listOf(KEPT_MASK_HUE, KEPT_MASK_SATURATION, KEPT_MASK_BRIGHTNESS).map { interfacePrefs.getFloat(it, 0f) }
            keptColours.keep(brush, mask)
        }
        // the colours as they were last left
        val (h, s, v) = keptColours.brush()
        hue = h
        saturation = s
        brightness = v
        otherColour = keptColours.mask().toFloatArray()
        secondaryState = secondRgbOf(keptColours.second())
    }

    /** Keeps the brush colour and the masks' for the next start (the core writes them soon, off this thread). */
    private fun keepColour() {
        val now = listOf(hue, saturation, brightness)
        val other = otherColour.toList()
        if (onMask) keptColours.keep(other, now) else keptColours.keep(now, other)
    }

    /**
     * A mask became current, or stopped being: the colour trades places with the other kind's, as
     * masks paint with a colour of their own.
     */
    private fun followMaskColour() {
        val mask = layers.firstOrNull { it.current }?.kind == LayerType.MASK
        if (mask == onMask) return
        onMask = mask
        val now = floatArrayOf(hue, saturation, brightness)
        val next = otherColour
        // set aside first: the colour kept as it changes pairs the right two
        otherColour = now
        setColor(next[0], next[1], next[2])
    }

    /** The colour panel's mode, kept from one session to the next. */
    private var colorModeState by mutableStateOf(ColorMode.entries.getOrElse(interfacePrefs.getInt(COLOR_MODE, ColorMode.DISC.ordinal)) { ColorMode.DISC })
    var colorMode: ColorMode
        get() = colorModeState
        set(mode) {
            colorModeState = mode
            interfacePrefs.edit().putInt(COLOR_MODE, mode.ordinal).apply()
        }

    /**
     * The colour model the colour panel's disc, Classic and Value work in (HSB, the panel's own,
     * unless another is chosen on its model button), kept from one session to the next.
     */
    var colourModel by mutableStateOf(interfacePrefs.getString(COLOUR_MODEL, null)?.let(::colourModelOfKey) ?: ColourModel.HSB)
        private set

    fun changeColourModel(model: ColourModel) {
        colourModel = model
        interfacePrefs.edit().putString(COLOUR_MODEL, colourModelKey(model)).apply()
    }

    /** Where the colour painted with stands in [colourModel], kept while it is still the colour. */
    val colourPlace = ColourPlace()

    /** The side bar on the right edge instead of the left. */
    var rightHanded by mutableStateOf(interfacePrefs.getBoolean(RIGHT_HANDED, false))
        private set

    /** How long two fingers are held before undo repeats, seconds. */
    var rapidUndoDelay by mutableStateOf(interfacePrefs.getFloat(RAPID_UNDO_DELAY, 0.65f))
        private set

    /** Brush cursor: the brush's outline where the pen paints or hovers. */
    var brushCursorOn by mutableStateOf(interfacePrefs.getBoolean(BRUSH_CURSOR, true))
        private set

    fun changeBrushCursor(on: Boolean) {
        brushCursorOn = on
        if (!on) cursorAt = null
        interfacePrefs.edit().putBoolean(BRUSH_CURSOR, on).apply()
    }

    /** Where the brush cursor is (window pixels), and its radius there; none while not shown. */
    var cursorAt by mutableStateOf<Offset?>(null)
    var cursorRadius by mutableStateOf(0f)
        private set

    /** The current brush's own outline, used when the cursor's style is per brush: 0 none, 1 contrast, 2 the colour. */
    var cursorOutline by mutableStateOf(1)
        private set

    /** The brush's own shape for the cursor: loops of x, y in brush diameters (none: the round tip's circle). */
    var cursorShape by mutableStateOf<List<List<Float>>>(emptyList())
        private set

    /** Per point of [cursorShape], which way (and how far per unit) its light edge lies outside it. */
    var cursorEdges by mutableStateOf<List<List<Float>>>(emptyList())
        private set

    /**
     * How far the cursor's shape is turned on the screen past its own rotation (radians, clockwise),
     * as the stamps it stands for are (the core's): painting, as the newest stamp; hovering, as one
     * laid there, going the way the pen goes and held as it is.
     */
    var cursorTurn by mutableStateOf(0f)
        private set

    /** The cursor shows where the pen hovers (not where it paints). */
    var cursorHovering by mutableStateOf(false)
        private set

    /** The brush's stamp the cursor fills while the pen hovers (its Hover fill: none, or the shape it paints), as a coverage mask. */
    var cursorFill by mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null)
        private set

    /**
     * How the fill shows: as the brush would paint at its estimated hover pressure, a share of the
     * cursor's diameter and of the opacity painted with (the core's).
     */
    var cursorFillLook by mutableStateOf(io.github.artcraftandroid.procraft.core.HoverFill(1f, 1f))
        private set

    /**
     * How strongly the cursor's outline and its fill show (0..1): painting, the outline whole;
     * hovering, each fading in once the pen has hovered a moment (the core's), none as it comes
     * back from a stroke, so nothing stands over the picture between strokes.
     */
    var cursorShown by mutableFloatStateOf(1f)
        private set
    var cursorFillShown by mutableFloatStateOf(0f)
        private set

    /** What names the brush's shape loops and its stamp the cursor has (the core's), to be sent again only when they change. */
    private var cursorShapeKey = 0UL
    private var cursorStampKey = 0UL

    /** The brush's stamp as last sent, whether or not it fills the cursor now. */
    private var cursorStamp: androidx.compose.ui.graphics.ImageBitmap? = null

    /** When the hover began (uptime ms). */
    private var hoverBegan = 0L

    /** The last hover, to show the cursor fading in while the pen holds still (no moves come). */
    private var lastHover: Triple<Offset, io.github.artcraftandroid.procraft.core.CursorPen?, Float?>? = null
    private var hoverFading: kotlinx.coroutines.Job? = null

    /** When the brush cursor shows: while the pen hovers, while painting, or both. */
    enum class CursorShows { HOVERING, PAINTING, BOTH }

    /** How it is drawn: light and dark rings, in the colour painted with, or the brush's own grey ring. */
    enum class CursorStyle { CONTRAST, COLOR, BRUSH }

    var cursorShows by mutableStateOf(CursorShows.entries.getOrElse(interfacePrefs.getInt(CURSOR_SHOWS, 0)) { CursorShows.HOVERING })
        private set
    var cursorStyle by mutableStateOf(CursorStyle.entries.getOrElse(interfacePrefs.getInt(CURSOR_STYLE, 2)) { CursorStyle.BRUSH })
        private set

    fun changeCursorShows(v: CursorShows) {
        cursorShows = v
        interfacePrefs.edit().putInt(CURSOR_SHOWS, v.ordinal).apply()
    }

    fun changeCursorStyle(v: CursorStyle) {
        cursorStyle = v
        interfacePrefs.edit().putInt(CURSOR_STYLE, v.ordinal).apply()
    }

    /** The palettes show as cards (named tiles) rather than compact rows of swatches. */
    var paletteCards by mutableStateOf(interfacePrefs.getBoolean(PALETTE_CARDS, false))
        private set

    fun changePaletteCards(on: Boolean) {
        paletteCards = on
        interfacePrefs.edit().putBoolean(PALETTE_CARDS, on).apply()
    }

    /** The short colour panel shows the colour history under the picker, rather than the active palette. */
    var colorHistoryShown by mutableStateOf(interfacePrefs.getBoolean(COLOR_HISTORY_SHOWN, false))
        private set

    fun changeColorHistoryShown(on: Boolean) {
        colorHistoryShown = on
        interfacePrefs.edit().putBoolean(COLOR_HISTORY_SHOWN, on).apply()
    }

    /** Project canvas: the canvas, without the interface, on a second display when there is one. */
    var projectCanvas by mutableStateOf(interfacePrefs.getBoolean(PROJECT_CANVAS, false))
        private set

    fun changeProjectCanvas(on: Boolean) {
        projectCanvas = on
        interfacePrefs.edit().putBoolean(PROJECT_CANVAS, on).apply()
    }

    // the second display's window while it is shown, and its size
    private var projection: Triple<android.view.Surface, Int, Int>? = null

    /** The second display's window came ([surface], [width] × [height]) or went (null). */
    fun setProjectionSurface(surface: android.view.Surface?, width: Int = 0, height: Int = 0) {
        val same = surface != null && projection?.first == surface
        projection = surface?.let { Triple(it, width, height) }
        if (same) session?.resizeProjection(width.toUInt(), height.toUInt()) else attachProjection()
    }

    /** The open artwork shows on the second display, if there is one. */
    private fun attachProjection() {
        val s = session ?: return
        val (surface, w, h) = projection ?: return s.detachProjection()
        val id = NativeWindows.acquire(surface)
        if (id != 0L) runCatching { s.attachProjection(id.toULong(), w.toUInt(), h.toUInt()) }
    }

    /** Brush scaling relative to the screen (else to the canvas). */
    var brushOnScreen by mutableStateOf(interfacePrefs.getBoolean(BRUSH_ON_SCREEN, false))
        private set

    fun changeBrushScaling(onScreen: Boolean) {
        brushOnScreen = onScreen
        session?.setBrushScaling(onScreen)
        interfacePrefs.edit().putBoolean(BRUSH_ON_SCREEN, onScreen).apply()
    }

    /**
     * Shows the brush cursor at window point [p] (or hides it), sized for the current brush and
     * zoom, as long as it shows when [hovering] (or painting); a hovering pen held as [pen] says
     * (none: a mouse, or a pen that doesn't tell).
     */
    fun showCursor(
        p: Offset?,
        hovering: Boolean = false,
        pen: io.github.artcraftandroid.procraft.core.CursorPen? = null,
        height: Float? = null,
    ) {
        val wanted = if (hovering) cursorShows != CursorShows.PAINTING else cursorShows != CursorShows.HOVERING
        if (!hovering || p == null) stopHoverFading()
        if (!brushCursorOn || p == null || !wanted) {
            // (hovering again, it goes on from where it comes back, fading in afresh)
            if (p == null || cursorHovering) session?.cursorHoverGone()
            cursorAt = null
            cursorHovering = false
            return
        }
        // where a stroke's sample there lands, as a plugin may move it: the cursor stands where the stroke goes
        val at = session?.cursorPoint(p.x, p.y)?.takeIf { it.size == 2 }?.let { Offset(it[0], it[1]) } ?: p
        // sized and styled as the brush is, read again now and then while it shows (the size may
        // have changed meanwhile), without waiting on the canvas: a frame holding it leaves the look
        // as it was, read again at the next move (painting, it is as big as its newest stamp, below)
        val now = android.os.SystemClock.uptimeMillis()
        if (cursorAt == null || now - cursorReadAt >= CURSOR_REREAD_MS) session?.let { s -> readCursorLook(s, now) }
        session?.let { s ->
            if (hovering) {
                // turned as a stamp laid where it hovers; fading in as the hover goes on
                val shown = s.cursorHoverAt(at.x, at.y, pen, now / 1000.0, height)
                cursorTurn = shown.turn
                cursorShown = shown.outline
                cursorFillShown = shown.fill
                // the size is the brush's while it hovers, its newest stamp's while it paints
                cursorRadius = cursorBrushRadius
                lastHover = Triple(p, pen, height)
                if (!cursorHovering) hoverBegan = now
                // (still fading in: shown again as it goes, though the pen holds still)
                if ((shown.outline < 1f || shown.fill < 1f) && now - hoverBegan < CURSOR_FADE_MS) fadeOnWhileStill()
            } else {
                // a stroke ends the hover: the next one fades in afresh
                if (cursorHovering) s.cursorHoverGone()
                cursorTurn = s.cursorTurn()
                cursorShown = 1f
                cursorFillShown = 0f
                cursorRadius = s.cursorRadius() ?: cursorBrushRadius
            }
        }
        cursorHovering = hovering
        cursorAt = at
    }

    /** The brush's own radius on the screen (window pixels), as the look last read said. */
    private var cursorBrushRadius = 0f

    /**
     * Reads the brush cursor's look (the core's, read without waiting on the canvas): its size,
     * outline, shape and hover fill, the shape and the stamp sent only when they change. A look
     * that can't be read now keeps the one before.
     */
    private fun readCursorLook(s: CanvasSession, now: Long) {
        val look = runCatching { s.cursorLook(CURSOR_FILL_MOST.toUInt(), cursorShapeKey, cursorStampKey) }.getOrNull() ?: return
        cursorReadAt = now
        cursorBrushRadius = look.diameter / 2f
        cursorOutline = look.outline
        look.shape?.let {
            cursorShape = it
            cursorEdges = outlineEdges(it)
            cursorShapeKey = look.shapeKey
        }
        look.stamp?.let {
            cursorStamp = fillPicture(it, look.side.toInt())
            cursorStampKey = look.stampKey
        }
        cursorFill = if (look.fill != null) cursorStamp else null
        look.fill?.let { cursorFillLook = it }
    }

    /**
     * A stamp [side] x [side] of coverage as a picture, white with its coverage as alpha; none for
     * one too faint to see (the outline shows instead).
     */
    private fun fillPicture(alpha: ByteArray, side: Int): androidx.compose.ui.graphics.ImageBitmap? {
        if (side < 1 || alpha.size < side * side || alpha.none { (it.toInt() and 0xFF) >= CURSOR_FILL_FAINTEST }) return null
        val colors = IntArray(side * side) { i -> (alpha[i].toInt() and 0xFF shl 24) or 0xFFFFFF }
        return android.graphics.Bitmap.createBitmap(colors, side, side, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
    }

    /** While the cursor fades in and the pen holds still (no moves come), it goes on fading in. */
    private fun fadeOnWhileStill() {
        if (hoverFading?.isActive == true) return
        hoverFading = viewModelScope.launch {
            kotlinx.coroutines.delay(CURSOR_FADE_STEP_MS)
            hoverFading = null
            val (p, pen, height) = lastHover ?: return@launch
            if (cursorHovering && cursorAt != null) showCursor(p, hovering = true, pen = pen, height = height)
        }
    }

    private fun stopHoverFading() {
        hoverFading?.cancel()
        hoverFading = null
        lastHover = null
    }

    /** When the cursor's size was last read (uptime ms). */
    private var cursorReadAt = 0L

    /** Where Liquify's ring is (window pixels), and its radius there: its reach while it is open. */
    var liquifyRingAt by mutableStateOf<Offset?>(null)
        private set
    var liquifyRingRadius by mutableStateOf(0f)
        private set

    /** Shows Liquify's ring at window point [p] (none hides it), sized for its brush and the zoom. */
    fun showLiquifyRing(p: Offset?) {
        val s = session
        if (p == null || s == null || adjustment != Adjustment.LIQUIFY) {
            liquifyRingAt = null
            return
        }
        liquifyRingRadius = io.github.artcraftandroid.procraft.core.liquifyReach(liquifySize) * s.info().zoom
        liquifyRingAt = p
    }

    /** The light interface: light grey panels and bars with dark text. */
    var lightInterface by mutableStateOf(interfacePrefs.getBoolean(LIGHT_INTERFACE, false).also { io.github.artcraftandroid.procraft.ui.Pc.light = it })
        private set

    fun changeLightInterface(on: Boolean) {
        lightInterface = on
        io.github.artcraftandroid.procraft.ui.Pc.light = on
        session?.setLightInterface(on)
        interfacePrefs.edit().putBoolean(LIGHT_INTERFACE, on).apply()
    }

    /** The plugins, their values kept with the interface settings, and what their page draws; the folders picked for them reached through the system's document trees, files made for them in the cache first. */
    val plugins = keptPlugins(app, interfacePrefs).also { it.useFolderAccess(SystemFolders(app), File(app.cacheDir, "folders").path) }
    var pluginList by mutableStateOf(plugins.plugins())
        private set

    /** Version 2 plugins' asks for a file (files.pick): the system's file picker (MainActivity sets its opener), one at a time, every ask answered once. */
    val pluginFiles = PluginFilePicks<android.net.Uri> { plugin, request, uri -> answerPluginFile(plugin, request, uri) }

    init {
        // version 2 plugins run on threads of their own: woken here to read what they changed
        plugins.usePlatform(
            AndroidPluginPlatform(
                wakeUp = { viewModelScope.launch { afterPlugins() } },
                askFolder = ::askPluginFolder,
                askFile = ::askPluginFile,
            ),
        )
    }

    /** Opens the system's folder picker for a plugin's ask (MainActivity's), true if it opened; null while there is no activity. */
    var openPluginFolderPicker: (() -> Boolean)? = null

    /** The plugin and request the folder picker shows for, until it answers. */
    private var pluginFolderAsk: Pair<String, ULong>? = null

    /** A version 2 plugin asked for a folder (files.pick_folder), from its thread: the system's folder picker shown, one at a time (an ask while it shows is answered as cancelled); what is picked, or nothing, always comes back to the plugin. */
    private fun askPluginFolder(plugin: String, request: ULong): Boolean {
        viewModelScope.launch {
            if (pluginFolderAsk != null) {
                plugins.folderPicked(plugin, request, null, "")
                return@launch
            }
            pluginFolderAsk = plugin to request
            if (openPluginFolderPicker?.invoke() != true) pluginFolderPicked(null)
        }
        return true
    }

    /** The folder picked with the system's picker at [tree] for the plugin that asked (null: cancelled): its permission kept, then granted to the plugin, shown on its card and told it. */
    fun pluginFolderPicked(tree: android.net.Uri?) {
        val (plugin, request) = pluginFolderAsk ?: return
        pluginFolderAsk = null
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                val app = getApplication<Application>()
                val kept = tree != null && runCatching { app.contentResolver.takePersistableUriPermission(tree, SystemFolders.KEPT) }
                    .onFailure { AppLog.e(TAG, "keeping a folder's permission for a plugin", it) }
                    .isSuccess
                if (kept && tree != null) {
                    plugins.folderPicked(plugin, request, tree.toString(), SystemFolders.shownName(app, tree) ?: "Folder")
                } else {
                    plugins.folderPicked(plugin, request, null, "")
                }
            }
            pluginsChanged()
        }
    }

    /** A version 2 plugin asked for a file (files.pick), from its thread: the system's file picker shown on the main thread ([pluginFiles]); what is picked, or nothing, always comes back to the plugin. */
    private fun askPluginFile(plugin: String, request: ULong, accept: List<String>): Boolean {
        viewModelScope.launch { pluginFiles.ask(plugin, request, accept) }
        return true
    }

    /** The file picked at [uri] for plugin [plugin]'s request [request] (null: cancelled), read whole up to [PluginFilePicks.MOST_BYTES] and handed to the plugin (copied into its folder's picked/); a file that can't be read, or a larger one, comes back as none. */
    private fun answerPluginFile(plugin: String, request: ULong, uri: android.net.Uri?) {
        viewModelScope.launch(Dispatchers.IO) {
            val bytes = uri?.let { picked ->
                runCatching { getApplication<Application>().contentResolver.openInputStream(picked)?.use { PluginFilePicks.readUpTo(it) } }
                    .onFailure { AppLog.e(TAG, "reading a file picked for a plugin", it) }
                    .getOrNull()
            }
            if (uri != null && bytes == null) AppLog.w(TAG, "a file picked for a plugin wasn't handed to it: unreadable or over ${PluginFilePicks.MOST_BYTES shr 20} MB")
            val name = if (uri != null && bytes != null) PluginFilePicks.shownName(fileName(uri)) else ""
            runCatching { plugins.filePicked(plugin, request, name, bytes) }.onFailure { AppLog.e(TAG, "handing a picked file to a plugin", it) }
        }
    }

    /** Restricted mode (Prefs › Plugins): while it's on, plugins from outside the app don't run. */
    var pluginsRestricted by mutableStateOf(plugins.restricted())
        private set

    /** Restricted mode being turned off, while its warning asks first. */
    var askingRestrictedOff by mutableStateOf(false)
        private set

    /** Restricted mode turned [on] or off; off asks first ([askingRestrictedOff]) unless [sure]. */
    fun changePluginsRestricted(on: Boolean, sure: Boolean = false) {
        if (!on && !sure) {
            askingRestrictedOff = true
            return
        }
        askingRestrictedOff = false
        plugins.setRestricted(on)
        pluginsRestricted = plugins.restricted()
        pluginsChanged()
    }

    fun cancelRestrictedOff() {
        askingRestrictedOff = false
    }

    /** What to ask on this start, if the app last ended in the foreground with plugins running: whether to start with them off. */
    var safeModeOffer by mutableStateOf(plugins.safeModeOffer())
        private set

    /** The answer to [safeModeOffer]: [turnOff] switches those plugins off (kept off), else they start as usual. */
    fun answerSafeMode(turnOff: Boolean) {
        val keys = plugins.answerSafeMode(turnOff)
        if (keys.isNotEmpty()) interfacePrefs.edit().apply { keys.forEach { putBoolean(it, false) } }.apply()
        safeModeOffer = null
        pluginsChanged()
    }

    /** What version 2 plugins changed off this thread, read again: their panel, their cards, what they said, and the app's commands they ran, done as the QuickMenu and keyboard do them. */
    private fun afterPlugins() {
        pluginPanel = plugins.panel()
        readDrawnPanel()
        readWebPanel()
        keepPluginControls(plugins.takeControlsSet())
        session?.let { s ->
            followPluginBrush(s)
            s.takeFailure()?.let { showNotice(it) }
        }
        readPlugins()
        for (command in plugins.takeCommands()) {
            when (command) {
                is io.github.artcraftandroid.procraft.core.AppCommand.Quick -> runQuickAction(command.action, Offset(command.x, command.y))
                is io.github.artcraftandroid.procraft.core.AppCommand.Key -> if (screen == Screen.CANVAS) runKeyShortcut(command.shortcut)
            }
        }
        refresh()
    }

    /** Whether a plugin draws in-betweens (the frame options then offer In-between). */
    var tweensOn by mutableStateOf(false)
        private set

    /** How many Reference windows may be open at once: as many as a plugin lets be, 1 with none. */
    var referenceWindowsAllowed by mutableStateOf(1)
        private set

    /** Counts the plugins' changes to how the interface looks, so what is worked out from them is worked out again. */
    var pluginLooks by androidx.compose.runtime.mutableIntStateOf(0)
        private set

    /**
     * Whether a plugin makes the strokes' sound, as last asked: only then does a hovering pen tell
     * the canvas where it is (each hover event would otherwise wait on the canvas for nothing).
     */
    var strokeSoundOn = false
        private set

    // the interface's accent as the plugins give it
    init { followPluginLooks() }

    /** What the plugins change in how the interface looks: its accent, Classic's picker and menu, the floating colours and panels, the notices; and whether strokes are heard. */
    private fun followPluginLooks() {
        io.github.artcraftandroid.procraft.ui.Pc.accentGiven = io.github.artcraftandroid.procraft.ui.Pc.accentOf(plugins)
        io.github.artcraftandroid.procraft.ui.Pc.sliderLook = plugins.sliderLook()
        io.github.artcraftandroid.procraft.ui.Pc.colourTriangle = plugins.colourTriangle()
        io.github.artcraftandroid.procraft.ui.Pc.colourSteps = plugins.colourSteps()
        io.github.artcraftandroid.procraft.ui.Pc.colourBefore = plugins.colourBefore()
        io.github.artcraftandroid.procraft.ui.Pc.picker = if (plugins.pickerOn()) {
            io.github.artcraftandroid.procraft.ui.ClassicPicker(
                pick = { x, y -> plugins.pickerPick(x, y) },
                point = { s, v -> plugins.pickerPoint(s, v) },
                picture = { hue, n -> session?.pickerPicture(hue, n.toUInt()) },
                hue = { x, y -> plugins.pickerHue(x, y) },
                huePoint = { h -> plugins.pickerHuePoint(h) },
            )
        } else {
            null
        }
        io.github.artcraftandroid.procraft.ui.Pc.partScales = io.github.artcraftandroid.procraft.core.InterfacePart.entries.map { plugins.interfacePartScale(it) }
        io.github.artcraftandroid.procraft.ui.Pc.floatingPickerOnly = plugins.floatingPickerOnly()
        val choices = plugins.menuChoices(io.github.artcraftandroid.procraft.core.PluginMenuPlace.CLASSIC)
        io.github.artcraftandroid.procraft.ui.Pc.classicMenu = choices.takeIf { it.isNotEmpty() }?.let { io.github.artcraftandroid.procraft.ui.ClassicMenu(it, ::choosePluginChoice) }
        io.github.artcraftandroid.procraft.ui.Pc.floatingPanels = io.github.artcraftandroid.procraft.core.FloatingPanel.entries.filter { plugins.floats(it) }.toSet()
        io.github.artcraftandroid.procraft.ui.Pc.noticesShown = io.github.artcraftandroid.procraft.core.NoticeKind.entries.filter { plugins.showsNotice(it) }.toSet()
        tweensOn = plugins.tweens()
        pluginLooks++
        referenceWindowsAllowed = plugins.referenceWindows().toInt().coerceAtLeast(1)
        followStrokeSound()
    }

    /**
     * What the library's sample strokes are tinted with as a plugin colours them by the colour now:
     * each brush's, then the brush in use's (on the accent); none, as the interface draws them.
     */
    fun previewTints(): Pair<androidx.compose.ui.graphics.Color?, androidx.compose.ui.graphics.Color?> {
        val s = session ?: return null to null
        val tint = { chosen: Boolean -> s.brushPreviewColour(chosen)?.let { androidx.compose.ui.graphics.Color(0xFF000000L or it.toLong()) } }
        return tint(false) to tint(true)
    }

    /** The strokes' sound (a plugin's), played while an artwork is open and the app in front. */
    private val strokeSound = StrokeSound()

    /**
     * Tells why the open artwork's autosave failed, or what the GPU couldn't do (a smudge it had no
     * memory for, its device lost), a few seconds apart after each change and for as long as the
     * artwork has changes not yet saved; nothing while all is saved or the app is away.
     */
    private val failureWatch = WhileNeeded(viewModelScope, SAVE_FAILURE_POLL_MS, Dispatchers.IO) {
        val s = session ?: return@WhileNeeded false
        s.takeSaveFailure()?.let { told(Result.failure(Exception(it))) }
        // opened again from its folder after the graphics stopped: its layers read again
        val reopened = s.reopenedAfterLoss()
        if (reopened != reopenedSeen) withContext(Dispatchers.Main) { if (session === s) reopenedAgain(reopened) }
        s.takeFailure()?.let { withContext(Dispatchers.Main) { showNotice(it, warning = true) } }
        session === s && s.editsSaved() != s.edits()
    }

    /** How many times the open artwork was opened again after the graphics stopped, as last read. */
    private var reopenedSeen = 0uL

    /** The open artwork was opened again from its folder after the graphics stopped ([count] times): its layers, thumbnails and undo state read again. */
    private fun reopenedAgain(count: ULong) {
        reopenedSeen = count
        thumbnails.clear()
        thumbnailVersions.clear()
        refresh()
        refreshView()
        if (layersShown) refreshThumbnails()
    }

    /**
     * Whether the app is in front (started): away, the canvas draws nothing, the autosave and the
     * failure watch rest, the strokes' sound and an animation playing stop, and the interface's
     * own timers (a plugin filter's poll, an animated preview) wait.
     */
    var inFront by mutableStateOf(true)
        private set

    /** Plays the open artwork's strokes while a plugin makes their sound and the app is in front. */
    private fun followStrokeSound() {
        // set up before the session is, the first time
        @Suppress("SENSELESS_COMPARISON")
        if (strokeSound == null) return
        strokeSoundOn = plugins.makesStrokeSound()
        strokeSound.follow(strokeSoundHeard(session, inFront, screen == Screen.CANVAS), strokeSoundOn)
    }

    /** The app came to the front ([front]) or went behind: everything that runs by itself follows. */
    fun appInFront(front: Boolean) {
        if (front == inFront) return
        inFront = front
        // what safe mode reads on the next start: plugins running while the app is in front
        plugins.setForeground(front)
        followStrokeSound()
        session?.setShown(front)
        pad?.setShown(front)
        if (front) {
            failureWatch.resume()
        } else {
            failureWatch.pause()
            stopPlaying()
        }
        logActivity(front)
    }

    /** A touch landed on the canvas: the strokes' sound wakes if it rests. */
    fun canvasTouched() = strokeSound.wake()

    /** The open artwork's session's own work as last logged, and when (see [logActivity]). */
    private var activityLogged: Pair<Long, io.github.artcraftandroid.procraft.core.Activity>? = null

    /**
     * Puts in the log what the open artwork's session did by itself while the app was in front
     * (now going away, not [front]) or away (now back): frames drawn, the render thread's wakeups
     * and retries, the autosave's looks. Away, all should be none.
     */
    private fun logActivity(front: Boolean) {
        val s = session ?: run { activityLogged = null; return }
        val now = android.os.SystemClock.elapsedRealtime() to runCatching { s.activity() }.getOrNull()
        val (at, before) = activityLogged ?: (now.first to null)
        val after = now.second
        if (before != null && after != null) {
            val seconds = (now.first - at) / 1000
            AppLog.i(
                "activity",
                "${if (front) "away" else "in front"} $seconds s: ${after.frames - before.frames} frames drawn, " +
                    "${after.wakeups - before.wakeups} render wakeups, ${after.retries - before.retries} retries, " +
                    "${after.autosaveLooks - before.autosaveLooks} autosave looks, " +
                    "${after.coalesced - before.coalesced} frames waited for the GPU",
            )
        }
        activityLogged = after?.let { now.first to it }
    }

    /** How big the interface shows now, as a plugin says (1: as measured). */
    var interfaceShown = 1f
        private set

    /** Turns a plugin on or off: it goes on or off its hooks at once, and its values wait for it. */
    fun setPluginOn(plugin: io.github.artcraftandroid.procraft.core.PluginInfo, on: Boolean) {
        if (!plugins.setOn(plugin.id, on)) return
        interfacePrefs.edit().putBoolean(plugin.onKey, on).apply()
        pluginsChanged()
    }

    /** Words for someone who changed a setting that now comes as a plugin, said once. */
    var movedNotice by mutableStateOf(plugins.takeMovedNotice())
        private set

    fun movedNoticeRead() {
        movedNotice = null
    }

    /**
     * The 32-bit build running on a tablet that runs 64-bit apps: the 64-bit build is the one for
     * it (newer Android warns about 32-bit apps). Said once for each version.
     */
    var wrongBuildNotice by mutableStateOf(
        !android.os.Process.is64Bit() && android.os.Build.SUPPORTED_64_BIT_ABIS.isNotEmpty() &&
            interfacePrefs.getString(WRONG_BUILD_SAID, null) != appVersion(),
    )
        private set

    fun wrongBuildNoticeRead() {
        wrongBuildNotice = false
        interfacePrefs.edit().putString(WRONG_BUILD_SAID, appVersion()).apply()
    }

    private fun appVersion(): String =
        getApplication<Application>().let { a -> runCatching { a.packageManager.getPackageInfo(a.packageName, 0).versionName }.getOrNull() } ?: ""

    /** A plugin file waiting on the one screen that asks about it, and what it holds. */
    var pluginOffer by mutableStateOf<io.github.artcraftandroid.procraft.core.PluginOffer?>(null)
        private set
    private var offeredPlugin: ByteArray? = null

    /** Whether [uri] is a plugin file, by its name. */
    /** What a plugin file's name ends with: the format's every name, and ProCraft's old one. */
    private val pluginEndings = listOf(".craft-plugin", ".procraft-plugin", ".tooncraft-plugin", ".procraftplugin")

    fun isPluginFile(uri: android.net.Uri) = fileName(uri)?.let { name -> pluginEndings.any { name.endsWith(it, ignoreCase = true) } } == true

    /** Asks about the plugin file at [uri]: nothing in it runs, and nothing is kept until it is accepted. What can't be imported says why. */
    fun offerPlugin(uri: android.net.Uri) {
        viewModelScope.launch {
            val most = io.github.artcraftandroid.procraft.core.pluginFileMostBytes().toLong() + 1
            val bytes = withContext(Dispatchers.IO) {
                runCatching {
                    getApplication<Application>().contentResolver.openInputStream(uri)?.use { input ->
                        // no further than a file that can be taken, whatever it is
                        val out = java.io.ByteArrayOutputStream()
                        val chunk = ByteArray(64 * 1024)
                        while (out.size() < most) {
                            val read = input.read(chunk)
                            if (read < 0) break
                            out.write(chunk, 0, read)
                        }
                        out.toByteArray()
                    }
                }.getOrNull()
            }
            if (bytes == null) {
                message = "This file can't be read."
                return@launch
            }
            val offer = plugins.inspect(bytes)
            if (offer.refused != null) {
                message = offer.refused
                return@launch
            }
            offeredPlugin = bytes
            pluginOffer = offer
        }
    }

    fun declinePlugin() {
        offeredPlugin = null
        pluginOffer = null
    }

    /** Imports the file asked about; it shows at once. */
    fun acceptPlugin() {
        val bytes = offeredPlugin
        declinePlugin()
        message = bytes?.let(plugins::install)
        pluginsChanged()
    }

    /** Moves plugin [id] to place [to] on the Plugins page, the order kept for the next start; said once if it couldn't be. */
    fun movePlugin(id: String, to: Int) {
        plugins.movePlugin(id, to.coerceAtLeast(0).toUInt())?.let { message = it }
        pluginList = plugins.plugins()
    }

    /** Removes an imported plugin, its folder and its values (the page asks first); it goes at once. */
    fun removePlugin(plugin: io.github.artcraftandroid.procraft.core.PluginInfo) {
        val forget = plugins.remove(plugin.id)
        if (forget == null) {
            message = "This plugin couldn't be removed."
            return
        }
        val edit = interfacePrefs.edit()
        forget.forEach(edit::remove)
        edit.apply()
        pluginsChanged()
    }

    /**
     * A plugin's action [key] run on the artwork, off the main thread (it may take seconds): the panel closes so what it
     * does shows, and what it says, or its stopping, is told. [at]: where the pen was whose button ran it (window pixels),
     * where a ring it shows opens.
     */
    fun runPluginAction(key: String, at: Offset? = null) {
        val s = session ?: return
        closePanels()
        viewModelScope.launch {
            withContext(Dispatchers.Default) {
                if (at != null) plugins.runActionAt(key, s, at.x, at.y) else plugins.runAction(key, s)
            }
            pluginPanel = plugins.panel()
            keepPluginControls(plugins.takeControlsSet())
            followPluginBrush(s)
            s.takeFailure()?.let { showNotice(it) }
            readPlugins()
            if (s.takeBrushesChanged()) libraryChanged()
            refresh()
            // an action may turn the view, settling into place
            followView()
        }
    }

    /** The panel a plugin's action showed, while it is open. */
    var pluginPanel by mutableStateOf<io.github.artcraftandroid.procraft.core.PluginPanel?>(null)
        private set

    /** Row [row] of the plugin's panel touched with [value]: told to the plugin off the main thread, and the panel shown as it answers (or closed). */
    fun touchPluginPanel(row: Int, value: Float) {
        val s = session ?: return
        viewModelScope.launch {
            withContext(Dispatchers.Default) { plugins.panelTouched(row.toUInt(), value, s) }
            pluginPanel = plugins.panel()
            keepPluginControls(plugins.takeControlsSet())
            followPluginBrush(s)
            s.takeFailure()?.let { showNotice(it) }
            readPlugins()
            // a plugin's studio changed a brush: read again and kept
            if (s.takeBrushesChanged()) libraryChanged()
            refresh()
        }
    }

    fun closePluginPanel() {
        plugins.closePanel()
        pluginPanel = null
        readDrawnPanel()
        readWebPanel()
    }

    /** The panel of a plugin's own page, while it shows ([io.github.artcraftandroid.procraft.ui.WebPanelView] shows it in a WebView). */
    var webPanel by mutableStateOf<io.github.artcraftandroid.procraft.core.WebPanel?>(null)
        private set

    /** Runs scripts in the web panel's page, while its WebView is there (set by it). */
    var webPanelRuns: ((List<String>) -> Unit)? = null

    /** The web panel read again, and what its plugin posted to its loaded page handed to it. */
    private fun readWebPanel() {
        webPanel = plugins.webPanel()
        val scripts = plugins.takeWebScripts()
        if (scripts.isNotEmpty()) webPanelRuns?.invoke(scripts)
    }

    /** How the web panel's page's request for [url] is answered (any thread). */
    fun webPanelRequest(url: String) = plugins.webPanelRequest(url)

    /** Whether the web panel's page may go to [url]: only its own pages. */
    fun webPanelNavigates(url: String) = plugins.webPanelNavigates(url)

    /** The web panel's page started loading: its plugin's posts wait for it. */
    fun webPanelLoading() = plugins.webPanelLoading()

    /** The web panel's page loaded: the scripts handing it what waited, to run now. */
    fun webPanelLoaded(): List<String> = plugins.webPanelLoaded()

    /** The web panel's page posted [text] (any thread): told to its plugin. */
    fun webPanelMessage(text: String) {
        plugins.webPanelMessage(text)
    }

    /** The panel a plugin draws itself, while it shows ([io.github.artcraftandroid.procraft.ui.DrawnPanelView] paints its picture). */
    var drawnPanel by mutableStateOf<io.github.artcraftandroid.procraft.core.DrawnPanel?>(null)
        private set

    /** Its pictures' images, decoded once, by plugin and path (null: none, or it doesn't decode). */
    private val drawnImages = HashMap<String, androidx.compose.ui.graphics.ImageBitmap?>()

    private fun readDrawnPanel() {
        drawnPanel = plugins.drawnPanel()
        if (drawnPanel == null) drawnImages.clear()
    }

    /** A touch on the drawn panel, at ([x], [y]) in its points, with a pen's [pressure]: told to its plugin. */
    fun touchDrawnPanel(pointer: io.github.artcraftandroid.procraft.core.DrawnPointer, x: Float, y: Float, pressure: Float?) {
        plugins.drawnPanelPointer(pointer, x, y, pressure)
    }

    /** The size the drawn panel is laid out at, in points: its plugin draws for it. */
    fun sizeDrawnPanel(width: Float, height: Float) = plugins.drawnPanelSize(width, height)

    /** Image [asset] of plugin [plugin], whose drawn panel shows, decoded once and kept. */
    fun drawnPanelImage(plugin: String, asset: String): androidx.compose.ui.graphics.ImageBitmap? =
        drawnImages.getOrPut("$plugin/$asset") {
            plugins.drawnPanelImage(asset)?.let { bytes ->
                android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            }
        }

    /** The colour and the brush as a plugin's action or panel left them (it may set either). */
    private fun followPluginBrush(s: CanvasSession) {
        val c = s.color()
        val rgb = c.take(3).map { (it.coerceIn(0f, 1f) * 255f).roundToInt() }.let { (r, g, b) -> (r shl 16) or (g shl 8) or b }
        if (c.size >= 3 && rgb != colorRgb()) setRgb(rgb)
        val brush = s.currentBrush()
        if (brush.set != currentBrush?.set || brush.index != currentBrush?.index) {
            currentBrush = brush
            readSliders()
            keepChoices(s)
        }
    }

    /** A plugin's switch flipped; a key no control has changes nothing. */
    fun setPluginSwitch(key: String, on: Boolean) {
        if (!plugins.setSwitch(key, on)) return
        interfacePrefs.edit().putBoolean(key, on).apply()
        pluginsChanged()
    }

    /** A choice picked from a plugin's menu by its [key]: the controls it set kept as the card keeps them; one no plugin on offers changes nothing. */
    fun choosePluginChoice(key: String) {
        keepPluginControls(plugins.choose(key))
    }

    /** Plugins' controls [changed] other than on their cards (a menu's choice, their own code): kept as the card keeps them, and the artwork follows. */
    private fun keepPluginControls(changed: List<io.github.artcraftandroid.procraft.core.PluginControl>) {
        if (changed.isEmpty()) return
        val edit = interfacePrefs.edit()
        for (c in changed) {
            when (c) {
                is io.github.artcraftandroid.procraft.core.PluginControl.Switch -> edit.putBoolean(c.control.key, c.control.on)
                is io.github.artcraftandroid.procraft.core.PluginControl.Slider ->
                    if (io.github.artcraftandroid.procraft.core.pluginSliderWhole(c.control)) edit.putInt(c.control.key, c.control.value.roundToInt()) else edit.putFloat(c.control.key, c.control.value)
                is io.github.artcraftandroid.procraft.core.PluginControl.File -> Unit
                is io.github.artcraftandroid.procraft.core.PluginControl.Folder -> Unit
                is io.github.artcraftandroid.procraft.core.PluginControl.Texture -> edit.putInt(c.control.key, c.control.value)
            }
        }
        edit.apply()
        pluginsChanged()
    }

    /** A plugin's slider let go at [value]; a key no control has changes nothing. A count stays kept as a whole number. */
    fun setPluginSlider(slider: io.github.artcraftandroid.procraft.core.PluginSlider, value: Float) {
        val landed = plugins.setSlider(slider.key, value) ?: return
        val edit = interfacePrefs.edit()
        if (io.github.artcraftandroid.procraft.core.pluginSliderWhole(slider)) edit.putInt(slider.key, landed.roundToInt()) else edit.putFloat(slider.key, landed)
        edit.apply()
        pluginsChanged()
    }

    /** A sound picked at [uri] for a plugin's file control [key]: read in the background (any sound Android can play, a minute of it at most), then kept with the plugin; told if it can't be used. */
    fun pickPluginSound(key: String, uri: android.net.Uri) {
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                val wav = decodedSound(getApplication(), uri) ?: return@withContext false
                plugins.setSoundFile(key, fileName(uri) ?: "Recording", wav)
            }
            if (kept) pluginsChanged() else message = "This sound couldn't be used."
        }
    }

    /** A picture picked at [uri] for a plugin's file control [key]: read in the background, then kept with the plugin; told if it can't be used. */
    fun pickPluginPicture(key: String, uri: android.net.Uri) {
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                val bytes = runCatching {
                    getApplication<Application>().contentResolver.openInputStream(uri)?.use { it.readBytes() }
                }.getOrNull() ?: return@withContext false
                plugins.setPictureFile(key, fileName(uri) ?: "Picture", bytes)
            }
            if (kept) pluginsChanged() else message = "This picture couldn't be used. Pick a PNG or a JPEG."
        }
    }

    /** A plugin's texture control [key] set to [value] (a grain's number in the Source Library, 0 for none, below 0 one of the plugin's own pictures); a key no texture has changes nothing. */
    fun setPluginTexture(key: String, value: Int) {
        val landed = plugins.setTexture(key, value) ?: return
        interfacePrefs.edit().putInt(key, landed).apply()
        pluginsChanged()
    }

    /** A picture picked at [uri] into a plugin's file control [file], then chosen for its texture control [texture] as [value]; told if it can't be used. */
    fun pickPluginTexture(texture: String, file: String, value: Int, uri: android.net.Uri) {
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                val bytes = runCatching {
                    getApplication<Application>().contentResolver.openInputStream(uri)?.use { it.readBytes() }
                }.getOrNull() ?: return@withContext false
                plugins.setPictureFile(file, fileName(uri) ?: "Picture", bytes)
            }
            if (kept) setPluginTexture(texture, value) else message = "This picture couldn't be used. Pick a PNG or a JPEG."
        }
    }

    /** The picture picked for a plugin's file control [key], small, for a texture's tile; null while none is. */
    fun pluginPictureThumbnail(key: String): ImageBitmap? {
        val p = plugins.pictureThumbnail(key, 256u) ?: return null
        val (w, h) = p.width.toInt() to p.height.toInt()
        if (w <= 0 || h <= 0 || p.pixels.size != w * h * 4) return null
        val argb = IntArray(w * h) { i ->
            val o = i * 4
            val c = { k: Int -> p.pixels[o + k].toInt() and 0xFF }
            (c(3) shl 24) or (c(0) shl 16) or (c(1) shl 8) or c(2)
        }
        return Bitmap.createBitmap(argb, w, h, Bitmap.Config.ARGB_8888).asImageBitmap()
    }

    /** A plugin's file control [key] lets its file go (a folder control its folder). */
    fun clearPluginFile(key: String) {
        if (plugins.clearFile(key)) pluginsChanged()
    }

    /** A folder picked with the system's picker at [tree] for a plugin's folder control [key]: its permission kept, then kept with the plugin; told if it can't be used. */
    fun pickPluginFolder(key: String, tree: android.net.Uri) {
        viewModelScope.launch {
            val kept = withContext(Dispatchers.IO) {
                val app = getApplication<Application>()
                runCatching { app.contentResolver.takePersistableUriPermission(tree, SystemFolders.KEPT) }
                    .onFailure { AppLog.e(TAG, "keeping a folder's permission", it) }
                    .isSuccess && plugins.setFolder(key, tree.toString(), SystemFolders.shownName(app, tree) ?: "Folder")
            }
            if (kept) pluginsChanged() else message = "This folder couldn't be used."
        }
    }

    /** The list as it stands: a plugin may have stopped on a stroke since it was read. */
    fun readPlugins() {
        pluginList = plugins.plugins()
        penActionKeys = plugins.actionsIn(io.github.artcraftandroid.procraft.core.PluginPlace.PEN).map { it.key }.toSet()
        followPluginLooks()
        followLayout()
    }

    /** What the plugins do now; one nothing answers to does nothing. */
    private fun pluginsChanged() {
        readPlugins()
        session?.let { s ->
            applyPlugins(s)
            // what they show changes with them: the layers' rows (a label a plugin gives), and the
            // library, once a plugin turned on gave it the brushes it comes with
            layers = s.layers()
            if (s.takeBrushesChanged()) libraryChanged()
        }
        // the bars as they show now
        applyFitInsets()
    }

    /** [s] goes by the plugins that reach a canvas. */
    private fun applyPlugins(s: CanvasSession) {
        s.usePlugins(plugins)
    }

    /** The interface shows at [size] now: what hit-tests its handles, and what clears its bars, go with it. */
    fun interfaceShownAt(size: Float) {
        if (size == interfaceShown) return
        interfaceShown = size
        session?.setInterfaceSize(size)
        applyFitInsets()
    }

    fun changeRapidUndoDelay(seconds: Float) {
        rapidUndoDelay = seconds.coerceIn(RAPID_UNDO_MIN_S, RAPID_UNDO_MAX_S)
        interfacePrefs.edit().putFloat(RAPID_UNDO_DELAY, rapidUndoDelay).apply()
    }

    /** How strongly what isn't selected is banded, 0..1. */
    var selectionVisibility by mutableStateOf(interfacePrefs.getFloat(SELECTION_VISIBILITY, 0.25f))
        private set

    fun changeSelectionVisibility(v: Float) {
        selectionVisibility = v.coerceIn(0f, 1f)
        session?.setSelectionVisibility(selectionVisibility)
        interfacePrefs.edit().putFloat(SELECTION_VISIBILITY, selectionVisibility).apply()
    }

    // pressure and smoothing, for every stroke

    var inputStabilization by mutableStateOf(interfacePrefs.getFloat(INPUT_STABILIZATION, 0f))
        private set
    var inputTipAttached by mutableStateOf(interfacePrefs.getBoolean(INPUT_TIP_ATTACHED, true))
        private set
    var inputMotionFiltering by mutableStateOf(interfacePrefs.getFloat(INPUT_MOTION, 0f))
        private set
    var inputMotionExpression by mutableStateOf(interfacePrefs.getFloat(INPUT_EXPRESSION, 0f))
        private set
    var inputPressureSmoothing by mutableStateOf(interfacePrefs.getFloat(INPUT_PRESSURE_SMOOTHING, 0f))
        private set
    var inputCurve by mutableStateOf(
        interfacePrefs.getString(INPUT_CURVE, null)?.split(',')?.mapNotNull { it.toFloatOrNull() }?.chunked(2)?.filter { it.size == 2 }
            ?.map { Offset(it[0], it[1]) }?.takeIf { it.size >= 2 } ?: listOf(Offset(0f, 0f), Offset(1f, 1f)),
    )
        private set

    fun changeInput(
        stabilization: Float = inputStabilization,
        motion: Float = inputMotionFiltering,
        expression: Float = inputMotionExpression,
        smoothing: Float = inputPressureSmoothing,
        curve: List<Offset> = inputCurve,
        tipAttached: Boolean = inputTipAttached,
    ) {
        inputStabilization = stabilization
        inputMotionFiltering = motion
        inputMotionExpression = expression
        inputPressureSmoothing = smoothing
        inputCurve = curve
        inputTipAttached = tipAttached
        interfacePrefs.edit()
            .putFloat(INPUT_STABILIZATION, stabilization).putFloat(INPUT_MOTION, motion)
            .putFloat(INPUT_EXPRESSION, expression).putFloat(INPUT_PRESSURE_SMOOTHING, smoothing)
            .putString(INPUT_CURVE, curve.joinToString(",") { "${it.x},${it.y}" })
            .putBoolean(INPUT_TIP_ATTACHED, tipAttached)
            .apply()
        applyInput()
    }

    fun resetInput() = changeInput(0f, 0f, 0f, 0f, listOf(Offset(0f, 0f), Offset(1f, 1f)), true)

    private fun applyInput() {
        session?.setInputSettings(inputStabilization, inputMotionFiltering, inputMotionExpression, inputPressureSmoothing, inputTipAttached, inputCurve.flatMap { listOf(it.x, it.y) })
    }

    fun changeRightHanded(on: Boolean) {
        rightHanded = on
        interfacePrefs.edit().putBoolean(RIGHT_HANDED, on).apply()
    }

    /** The actions panel's open tab, kept from one session to the next. */
    private var actionsTabState by mutableStateOf(interfacePrefs.getInt(ACTIONS_TAB, 0))
    var actionsTab: Int
        get() = actionsTabState
        set(tab) {
            actionsTabState = tab
            interfacePrefs.edit().putInt(ACTIONS_TAB, tab).apply()
        }

    /** The eyedropper, while it is open. */
    var picking by mutableStateOf<PickState?>(null)
        private set

    /** The modify button was pressed: the next touch on the canvas picks a colour (the touches know too). */
    private var pickNextShown by mutableStateOf(false)
    var pickNext: Boolean
        get() = pickNextShown
        set(value) {
            pickNextShown = value
            session?.setPickNext(value)
        }

    /** Transform is open (with a box when the layer holds anything). */
    var transforming by mutableStateOf(false)
        private set
    var transformBox by mutableStateOf<TransformBox?>(null)
        private set
    private val transformPrefs = app.getSharedPreferences("transform", android.content.Context.MODE_PRIVATE)
    /** The brushes in use and what has shipped, kept between artworks and launches. */
    private val brushPrefs = app.getSharedPreferences("brushes", android.content.Context.MODE_PRIVATE)
    /** The brush library as edited, in a file: brought-in brushes' images make it too big for preferences. */
    private val brushesDir = File(app.filesDir, "brushes")
    private val brushLibraryFile = File(brushesDir, "library.json")
    /** Writes of the library, one at a time. */
    private val brushLibraryWrites = Mutex()
    var transformKind by mutableStateOf(enumPref(TRANSFORM_KIND, TransformKind.FREEFORM))
        private set
    var interpolation by mutableStateOf(enumPref(INTERPOLATION, Interpolation.BILINEAR))
        private set
    var transformPopup by mutableStateOf(TransformPopup.NONE)
    /** Magnetics, snapping, and snapping's distance (1..50 points) and velocity (0..10). */
    var guides by mutableStateOf(
        GuideSettings(
            transformPrefs.getBoolean(MAGNETICS, false),
            transformPrefs.getBoolean(SNAPPING, false),
            transformPrefs.getFloat(SNAP_DISTANCE, 3f),
            transformPrefs.getFloat(SNAP_VELOCITY, 10f),
        ),
    )
        private set

    /** A warp shows and takes all 16 of its control points, not only its corners. */
    var advancedMesh by mutableStateOf(transformPrefs.getBoolean(ADVANCED_MESH, false))
        private set

    /** The selection tool is open. */
    var selecting by mutableStateOf(false)
        private set
    var selectionKind by mutableStateOf(enumPref(SELECTION_KIND, SelectionKind.FREEHAND))
        private set
    /** New shapes take away from the selection instead of adding to it. */
    var selectionRemoves by mutableStateOf(false)
        private set
    /** What is selected shows covered by the paint colour, filled with it as the tool closes; kept between launches. */
    var colorFill by mutableStateOf(transformPrefs.getBoolean(COLOR_FILL, false))
        private set
    var hasSelection by mutableStateOf(false)
        private set
    /** While the selection tool is open on a plugin's layer: the box round the strokes the selection takes (four corners, x then y, canvas pixels), else empty. */
    var takenBox by mutableStateOf<List<Float>>(emptyList())
        private set
    private var selectionPopupState by mutableStateOf(SelectionPopup.NONE)
    /** The popover over the selection toolbar; closing the feather popover keeps its feathering as one undo step. */
    var selectionPopup: SelectionPopup
        get() = selectionPopupState
        set(value) {
            if (selectionPopupState == SelectionPopup.FEATHER && value != SelectionPopup.FEATHER) {
                // after the feathering still on its way
                session?.let { s -> pourNow { s.selectFeatherDone() } }
                refreshFlags()
            }
            selectionPopupState = value
        }
    /** The feather popover's amount, 0..1. */
    var featherAmount by mutableFloatStateOf(0f)
        private set
    var savedSelections by mutableStateOf(0)
        private set
    /** Pictures of the kept selections, by index. */
    val savedThumbnails = mutableStateMapOf<Int, ImageBitmap>()
    /** The freehand path being drawn, in canvas pixels (closed by tapping its first point). */
    var freehand by mutableStateOf<List<Offset>>(emptyList())

    /** Where the selection tool's mark shows under the hovering pen or pointer (window pixels), if it does. */
    var selectMarkAt by mutableStateOf<Offset?>(null)
    /** The paths of the shapes joined to the selection while the tool has been open (canvas pixels), shown dashed. */
    var selectionOutlines by mutableStateOf<List<List<Offset>>>(emptyList())
        private set
    /** A rectangle or ellipse being dragged out: its corners in window pixels. */
    var shapeDrag by mutableStateOf<Pair<Offset, Offset>?>(null)
    /** A colour selection's threshold being dragged: where (window pixels), and the threshold (0..1). */
    var thresholdDrag by mutableStateOf<Pair<Offset, Float>?>(null)
    /** The colour selection's threshold, kept from one selection to the next (0..1). */
    var selectionThreshold by mutableFloatStateOf(transformPrefs.getFloat(SELECTION_THRESHOLD, 0.5f))
        private set

    /** The plugin's filter open, for its panel: its name and its controls. */
    var pluginFilter by mutableStateOf<io.github.artcraftandroid.procraft.core.PluginFilterShown?>(null)
        private set

    /** The adjustment open on the current layer, and its values. */
    var adjustment by mutableStateOf<Adjustment?>(null)
        private set
    var adjustAmount by mutableFloatStateOf(0f)
        private set
    var hue50 by mutableFloatStateOf(0.5f)
        private set
    var saturation50 by mutableFloatStateOf(0.5f)
        private set
    var brightness50 by mutableFloatStateOf(0.5f)
        private set
    /** The liquify brush: its way and sliders (0..1), and how much of it shows. */
    var liquifyKind by mutableStateOf(LiquifyKind.PUSH)
        private set
    var liquifySize by mutableFloatStateOf(0.5f)
        private set
    var liquifyPressure by mutableFloatStateOf(1f)
        private set
    var liquifyDistortion by mutableFloatStateOf(0f)
        private set
    var liquifyMomentum by mutableFloatStateOf(0.8f)
        private set
    var liquifyAmount by mutableFloatStateOf(1f)
        private set
    /** Liquify's mode list or adjust slider is open. */
    var liquifyPopup by mutableStateOf(0)
    var liquified by mutableStateOf(false)
        private set

    /** The adjustment is painted on with the brush (Pencil), and the Layer / Pencil choice is open. */
    var adjustPencil by mutableStateOf(false)
        private set
    var adjustModesOpen by mutableStateOf(false)
    /** Cloning: where the source is (canvas pixels). */
    var clonePuck by mutableStateOf<Offset?>(null)
        private set
    /** The canvas window's size (pixels) and the screen's density, for what starts in its middle. */
    var windowSize = Offset.Zero
    var screenDensity = 2f

    /** Pixels a dp of the interface. */
    val density get() = screenDensity * interfaceShown

    /** Where the adjustment's menu is open (window pixels), after a tap on the canvas. */
    var adjustMenuAt by mutableStateOf<Offset?>(null)
    /** Colour balance: the tone shown (shadows, midtones, highlights) and its nine sliders (0..1, 0.5 none). */
    var balanceTone by mutableStateOf(1)
        private set
    var balance by mutableStateOf(List(9) { 0.5f })
        private set
    /** Curves: the channel shown (all, red, green, blue) and each channel's points (0..1). */
    var curveChannel by mutableStateOf(0)
    /** How many curves the Curves panel offers: 4, or 5 (alpha last) for a filter layer's. */
    var curveChannels by mutableStateOf(4)
        private set
    var curves by mutableStateOf(List(4) { listOf(Offset(0f, 0f), Offset(1f, 1f)) })
        private set
    /** The gradient mapped by. */
    var gradientIndex by mutableStateOf(0)
        private set
    /** The gradient library, kept by the shared core (crates/core gradients.rs), each change written at once. */
    private val gradientLibrary = io.github.artcraftandroid.procraft.core.Gradients.open(File(app.filesDir, "gradients.json").path)
    /** The gradient library: ours, and those made or changed here. */
    var gradients by mutableStateOf(readGradients())
        private set

    private fun readGradients(): List<GradientPreset> = gradientLibrary.list().map { g ->
        GradientPreset(g.name, g.stops.map { it.position to (0xFF000000 or it.rgb.toLong()) })
    }
    /** The gradient being edited, by its place in [gradients]. */
    var gradientEditing by mutableStateOf<Int?>(null)
        private set
    /** Glitch: the kind shown and each kind's sliders (the last one its zoom). */
    var glitchKind by mutableStateOf(GlitchKind.ARTIFACT)
        private set
    var glitchValues by mutableStateOf(GLITCH_DEFAULTS)
        private set
    /** Noise: its kind, scale, octaves and turbulence (0..1), each channel its own, added or mixed in. */
    var noiseKind by mutableStateOf(NoiseKind.CLOUDS)
        private set
    var noiseScale by mutableFloatStateOf(0f)
        private set
    var noiseOctaves by mutableFloatStateOf(0f)
        private set
    var noiseTurbulence by mutableFloatStateOf(0.7f)
        private set
    var noiseMulti by mutableStateOf(false)
        private set
    var noiseAdded by mutableStateOf(true)
        private set
    /** Bloom: transition, size and burn (0..1). */
    var bloomTransition by mutableFloatStateOf(1f)
        private set
    var bloomSize by mutableFloatStateOf(0.3f)
        private set
    var bloomBurn by mutableFloatStateOf(0.35f)
        private set
    var halftoneKind by mutableStateOf(HalftoneKind.FULL_COLOR)
        private set
    /** Chromatic aberration: its kind and each kind's two sliders; displaced, how far (window pixels). */
    var chromaKind by mutableStateOf(ChromaticKind.PERSPECTIVE)
        private set
    var chromaValues by mutableStateOf(mapOf(ChromaticKind.PERSPECTIVE to listOf(0f, 0f), ChromaticKind.DISPLACE to listOf(0f, 0f)))
        private set
    /** Perspective blur: positional or directional, and (on the layer) its puck and a point along its arrow (canvas pixels). */
    var perspectiveKind by mutableStateOf(PerspectiveKind.POSITIONAL)
        private set
    var perspectivePuck by mutableStateOf<Pair<Offset, Offset>?>(null)
        private set

    /** The node held on the transform box and where the touch is (window pixels), while a drag lasts. */
    var transformHeld by mutableStateOf<Pair<TransformHandle, Offset>?>(null)
    /** The rotate or box-turning node just let go where the touch left it, springing back. */
    var transformLetGo by mutableStateOf<Pair<TransformHandle, Offset>?>(null)

    /** The view (canvas pixels to window pixels) as [a, b, c, d, e, f], read while something is drawn over the canvas. */
    var viewMatrix by mutableStateOf(listOf(1f, 0f, 0f, 1f, 0f, 0f))
        private set

    private var pickJob: Job? = null
    private var pendingPick: Pair<Float, Float>? = null

    // the palettes, kept by the shared core
    private val paletteStore = io.github.artcraftandroid.procraft.core.Palettes.open(File(app.filesDir, "palettes.json").path)
    var palettes by mutableStateOf<List<Palette>>(emptyList())
        private set

    /** The palette shown under the history in the other colour modes. */
    var defaultPalette by mutableStateOf(0)
        private set

    init {
        refreshPalettes()
        // colour profiles the user imported
        io.github.artcraftandroid.procraft.core.setProfileFolder(File(app.filesDir, "icc").path)
        // artworks being opened, noted until they show: one the app ended while opening is asked
        // about when next picked, not opened at once into the same end
        io.github.artcraftandroid.procraft.core.setOpenMarksFile(File(app.filesDir, "opening.txt").path)
        // layers may take half the device's memory, their textures a quarter: past that, those not
        // worked on are kept compressed off the GPU until needed (set before Custom Canvas asks)
        val memory = android.app.ActivityManager.MemoryInfo()
        app.getSystemService(android.app.ActivityManager::class.java)?.getMemoryInfo(memory)
        if (memory.totalMem > 0) {
            io.github.artcraftandroid.procraft.core.setLayerBudget((memory.totalMem / 2).toULong())
            io.github.artcraftandroid.procraft.core.setResidentBudget((memory.totalMem / 4).toULong())
        }
    }

    /** A CMYK canvas's inks for a colour and back, for the colour panel; null on an RGB canvas. */
    var inks by mutableStateOf<io.github.artcraftandroid.procraft.ui.Inks?>(null)
        private set

    /** How the colour panel and swatches show the canvas's colours: its space, its press. */
    private fun refreshCanvasSpace(s: CanvasSession) {
        // a canvas put in another profile may go into wide colour or out of it
        refreshWideColor(s)
        val name = s.profile()
        val space = io.github.artcraftandroid.procraft.ui.CanvasSpace
        val p3 = io.github.artcraftandroid.procraft.gallery.CanvasPreset.P3
        when {
            s.isCmyk() -> {
                space.set(true) { s.proofColor(it.toUInt()).toInt() }
                inks = io.github.artcraftandroid.procraft.ui.Inks(
                    { rgb -> s.cmykOf(rgb.toUInt()).toFloatArray().takeIf { it.size == 4 } ?: FloatArray(4) },
                    { v -> s.rgbOfCmyk(v.toList()).toInt() },
                )
                return
            }
            io.github.artcraftandroid.procraft.core.profileIsBuiltIn(name) -> space.set(name == p3)
            else -> space.set(true) { io.github.artcraftandroid.procraft.core.convertColor(it.toUInt(), name, p3).toInt() }
        }
        inks = null
    }

    /** Adds the colour profile file at [uri] to those a canvas can be in; its name, or null if it isn't one. */
    suspend fun importProfile(uri: android.net.Uri): String? {
        val resolver = getApplication<Application>().contentResolver
        val name = withContext(Dispatchers.IO) {
            runCatching { resolver.openInputStream(uri)?.use { it.readBytes() }?.let { io.github.artcraftandroid.procraft.core.importProfile(it) } }.getOrNull()
        }
        if (name == null) message = "This file isn't a color profile."
        return name
    }
    var harmonyKind by mutableStateOf(HarmonyKind.COMPLEMENTARY)

    var barsHidden by mutableStateOf(false)
        private set
    var panel by mutableStateOf(Panel.NONE)
        private set

    /** The colour panel floating, dragged out by its grabber: its window's top-left (window pixels). */
    var floatingColorsAt by mutableStateOf<androidx.compose.ui.geometry.Offset?>(null)

    init {
        // the colour panel opened and closed: closed on another colour, the one it opened on is
        // the one the colour button's hold goes back to
        viewModelScope.launch {
            androidx.compose.runtime.snapshotFlow { panel == Panel.COLOR || floatingColorsAt != null }
                .collect { shown -> colourHistory.panelShown(shown, colorRgb().toUInt(), onMask) }
        }
    }

    /** The colour panel's grabber is being dragged out: the panel stays, unseen, until let go. */
    var colorsUndocking by mutableStateOf(false)

    /**
     * The floating panels' places (the Layers panel and the brush library torn off while a plugin lets them float, the
     * colour panel too while one lays the panels out), each kept for each way the screen turns, with the interface
     * settings; the core works out where each goes, snapped, folded and docked as the plugins say. It reads the windows
     * kept before there were layouts, for the first place of each.
     */
    val panelLayout: io.github.artcraftandroid.procraft.core.PanelLayout = io.github.artcraftandroid.procraft.core.PanelLayout().also { layout ->
        val keys = listOf(io.github.artcraftandroid.procraft.core.panelLayoutKey()) +
            io.github.artcraftandroid.procraft.core.FloatingPanel.entries.map { io.github.artcraftandroid.procraft.core.floatingKey(it) }
        for (key in keys) interfacePrefs.getString(key, null)?.let { layout.readKept(key, it) }
    }

    /** Goes up as the layout changes: what shows the floating panels reads it, to show them again. */
    var layoutChanges by androidx.compose.runtime.mutableIntStateOf(0)
        private set

    /** How the plugins lay the panels out, as last asked. */
    var layoutLook by mutableStateOf(io.github.artcraftandroid.procraft.core.PanelLayoutLook(false, 0f, false, false, false, false, false))
        private set

    /** A panel's grabber is being dragged out: the panel stays, unseen, until let go, its window following the finger. */
    var panelUndocking by mutableStateOf<io.github.artcraftandroid.procraft.core.FloatingPanel?>(null)
        private set

    private fun pieceOf(panel: io.github.artcraftandroid.procraft.core.FloatingPanel) = when (panel) {
        io.github.artcraftandroid.procraft.core.FloatingPanel.LAYERS -> io.github.artcraftandroid.procraft.core.LayoutPiece.LAYERS
        io.github.artcraftandroid.procraft.core.FloatingPanel.BRUSHES -> io.github.artcraftandroid.procraft.core.LayoutPiece.BRUSHES
    }

    /** [piece] as it shows now (dp of the interface), while it does. */
    fun shownPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): io.github.artcraftandroid.procraft.core.PieceShown? {
        // (read where it shows, so it shows again as the layout changes)
        return layoutChanges.let { panelLayout.shown(piece) }
    }

    /** [panel]'s window, while it shows: torn off and not closed, and a plugin lets the panel float. */
    fun floatingWindow(panel: io.github.artcraftandroid.procraft.core.FloatingPanel): io.github.artcraftandroid.procraft.core.PieceShown? =
        shownPiece(pieceOf(panel))

    /** The Layers panel shows: hanging from its button, or floating. */
    val layersShown: Boolean get() = panel == Panel.LAYERS || floatingWindow(io.github.artcraftandroid.procraft.core.FloatingPanel.LAYERS) != null

    /** The layout changed: shown again, and what docked panels take from the drawing area told to the canvas. */
    private fun layoutChanged() {
        layoutChanges++
        val insets = panelLayout.canvasInsets()
        session?.setRoomInsets(insets.left * density, insets.top * density, insets.right * density, insets.bottom * density)
        // the colour panel floating where the layout has it
        if (layoutLook.on) {
            panelLayout.shown(io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS)?.let { floatingColorsAt = Offset(it.x * density, it.y * density) }
        }
    }

    /** Where the artwork's own Reference window shows (dp of the interface), or none: the panels snap against it. */
    fun tellReference(rect: io.github.artcraftandroid.procraft.core.LayoutRect?) {
        if (rect == referenceTold) return
        referenceTold = rect
        panelLayout.setReference(rect)
        layoutChanged()
    }

    private var referenceTold: io.github.artcraftandroid.procraft.core.LayoutRect? = null

    /** The layout as it is now, kept for the next start. */
    private fun keepLayout() {
        interfacePrefs.edit().putString(io.github.artcraftandroid.procraft.core.panelLayoutKey(), panelLayout.kept()).apply()
    }

    /**
     * The room the floating panels go in now: [room] (dp of the interface), clear of the side bar, in a window [width] by
     * [height] under a top bar [bar] down, the floating windows shown [scale] times as big.
     */
    fun layoutRoom(room: io.github.artcraftandroid.procraft.core.FloatingRoom, width: Float, height: Float, bar: Float, scale: Float) {
        val now = listOf(room.left, room.top, room.right, room.bottom, width, height, bar, scale)
        if (now == layoutRoomWas) return
        layoutRoomWas = now
        panelLayout.setRoom(room, width, height, bar, scale)
        layoutChanged()
    }

    /** The room as last told, so the same room tells nothing. */
    private var layoutRoomWas: List<Float>? = null

    /** The plugins changed: which panels float, and how they are laid out. */
    private fun followLayout() {
        panelLayout.follow(plugins)
        layoutLook = panelLayout.look()
        // (Collapse to edge turned on or off: the bars know at once, not only once they are told again)
        barLayout.setCollapsing(layoutLook.collapse)
        // the bars back where they always are as no plugin lets them move: no handles
        if (!layoutLook.edit && editingLayout) doneEditLayout()
        barChanges++
        // the colour panel kept floating comes back where it was
        if (layoutLook.on && floatingColorsAt == null && panelLayout.isOpen(io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS)) {
            floatingColorsAt = Offset.Zero
        }
        layoutChanged()
    }

    /**
     * [panel]'s grabber dragged out past its start, the finger at ([x], [y]) (dp of the interface): its window follows it,
     * as big as it was last left, its grabber under the finger.
     */
    fun undockPanel(panel: io.github.artcraftandroid.procraft.core.FloatingPanel, x: Float, y: Float) {
        if (panelUndocking != panel) {
            panelUndocking = panel
            panelLayout.openAt(pieceOf(panel), x, y, io.github.artcraftandroid.procraft.ui.FloatingGrabY)
        } else {
            panelLayout.drag(x, y)
        }
        layoutChanged()
    }

    /** [panel]'s grabber let go: it floats where it is, kept, and the panel that hung from its button closes. */
    fun undockedPanel(panel: io.github.artcraftandroid.procraft.core.FloatingPanel) {
        if (panelUndocking != panel) return
        panelUndocking = null
        if (panelLayout.letGo()) keepLayout()
        layoutChanged()
        closePanels()
        if (panel == io.github.artcraftandroid.procraft.core.FloatingPanel.LAYERS) refreshThumbnails()
    }

    /** [piece]'s strip or tab (or, [sizing], its corner) pressed: it moves (or is sized) with the finger until let go. */
    fun holdPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, sizing: Boolean, at: androidx.compose.ui.geometry.Offset) {
        piecePressed = at
        panelLayout.hold(piece, sizing, at.x, at.y)
    }

    /** Where the piece held was pressed (dp of the interface): the pointer is there plus the drag. */
    private var piecePressed = androidx.compose.ui.geometry.Offset.Zero

    /** The piece held dragged ([dx], [dy]) all told since it was pressed (dp of the interface). */
    fun dragPiece(dx: Float, dy: Float): io.github.artcraftandroid.procraft.core.PieceShown? {
        // (the finger's place, as the layout takes it: where it was let go decides a tab or a park)
        val shown = panelLayout.drag(piecePressed.x + dx, piecePressed.y + dy)
        layoutChanged()
        return shown
    }

    /** The piece held let go, kept where it is. */
    fun letGoPiece() {
        if (panelLayout.letGo()) keepLayout()
        layoutChanged()
    }

    /** [piece] folded to its tab, or unfolded. */
    fun foldPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, folded: Boolean) {
        panelLayout.setFolded(piece, folded)
        keepLayout()
        layoutChanged()
    }

    /** [panel]'s window closed by its Close: where it was and its size kept for when it floats again. */
    fun closeFloating(panel: io.github.artcraftandroid.procraft.core.FloatingPanel) {
        panelLayout.close(pieceOf(panel))
        keepLayout()
        layoutChanged()
    }

    /** A piece being dragged out by its grabber (not the Layers panel or the library): unseen where it was until let go. */
    var pieceUndocking by mutableStateOf<io.github.artcraftandroid.procraft.core.LayoutPiece?>(null)
        private set

    /** Whether the plugins let [piece] float now. */
    fun mayFloat(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): Boolean = layoutChanges.let { panelLayout.mayFloat(piece) }

    /** [piece] dragged out by its grabber past its start, the finger at ([x], [y]) (dp of the interface), its strip's middle [grab] down. */
    fun undockPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, x: Float, y: Float, grab: Float) {
        if (pieceUndocking != piece) {
            pieceUndocking = piece
            panelLayout.openAt(piece, x, y, grab)
        } else {
            panelLayout.drag(x, y)
        }
        layoutChanged()
    }

    /** [piece]'s grabber let go: it floats where it is, kept; a panel that hung from its button closes. */
    fun undockedPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece) {
        if (pieceUndocking != piece) return
        pieceUndocking = null
        if (panelLayout.letGo()) keepLayout()
        layoutChanged()
        if (piece == io.github.artcraftandroid.procraft.core.LayoutPiece.ACTIONS || piece == io.github.artcraftandroid.procraft.core.LayoutPiece.ADJUSTMENTS) {
            closePanels()
        }
    }

    /** [piece]'s window closed: a panel goes back to its button, a toolbar or an adjustment's controls to where they always are. */
    fun closePiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece) {
        panelLayout.close(piece)
        keepLayout()
        layoutChanged()
    }

    /** [piece]'s window hidden (from its menu), or shown again. */
    fun hidePiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, hidden: Boolean = true) {
        if (panelLayout.isHidden(piece) == hidden) return
        panelLayout.setHidden(piece, hidden)
        keepLayout()
        layoutChanged()
    }

    /** Every hidden window shown again. */
    fun showHiddenPieces() {
        panelLayout.showHidden()
        keepLayout()
        layoutChanged()
    }

    /** The windows hidden now. */
    fun hiddenPieces(): List<io.github.artcraftandroid.procraft.core.LayoutPiece> = layoutChanges.let { panelLayout.hiddenPieces() }

    /** [piece]'s window pinned over the others, or not. */
    fun pinPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, pinned: Boolean) {
        panelLayout.setPinned(piece, pinned)
        keepLayout()
        layoutChanged()
    }

    /** Whether [piece]'s window is pinned over the others. */
    fun pinnedPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): Boolean = layoutChanges.let { panelLayout.isPinned(piece) }

    /** [piece]'s window back where it first goes. */
    fun resetPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece) {
        panelLayout.resetPlace(piece)
        keepLayout()
        layoutChanged()
    }

    /** The panels [piece]'s window holds as tabs, the first holding its place; none while it holds it alone. */
    fun tabsOf(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): List<io.github.artcraftandroid.procraft.core.LayoutPiece> =
        layoutChanges.let { panelLayout.tabsOf(piece) }

    /** [piece], a tab of its window, shown there. */
    fun pickTab(piece: io.github.artcraftandroid.procraft.core.LayoutPiece) {
        panelLayout.setActiveTab(piece)
        keepLayout()
        layoutChanged()
    }

    /** [piece], a tab of its window, torn out with the finger at ([x], [y]) (dp of the interface): it follows the finger. */
    fun tearTab(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, x: Float, y: Float) {
        panelLayout.tearTab(piece, x, y, io.github.artcraftandroid.procraft.ui.FloatingGrabY)
        layoutChanged()
    }

    /** The tab torn out follows the finger, at ([x], [y]) (dp of the interface). */
    fun followTorn(x: Float, y: Float) {
        panelLayout.drag(x, y)
        layoutChanged()
    }

    /** The Tool Belt as it shows, while a plugin says so. */
    fun beltShown(): io.github.artcraftandroid.procraft.core.BeltShown? = layoutChanges.let { panelLayout.beltShown() }

    /**
     * Where the Tool Belt shows (dp of the interface): moved where Edit layout left it (a bar), else where [belt] says; told
     * to the layout, which parks what is let go on it.
     */
    fun beltPlace(belt: io.github.artcraftandroid.procraft.core.BeltShown): io.github.artcraftandroid.procraft.core.BarPlace {
        val k = belt.scale
        val (length, thickness) = belt.width * k to belt.height * k
        val own = io.github.artcraftandroid.procraft.core.BarPlace(belt.x, belt.y, false)
        barLayout.setBar(io.github.artcraftandroid.procraft.core.LayoutBar.BELT, own, length, thickness)
        val place = barChanges.let { barLayout.shown(io.github.artcraftandroid.procraft.core.LayoutBar.BELT) } ?: own
        val (w, h) = if (place.vertical) thickness to length else length to thickness
        panelLayout.setBeltPlace(io.github.artcraftandroid.procraft.core.LayoutRect(place.x, place.y, w, h))
        return place
    }

    /** [piece], parked on the Tool Belt, taken off: back where it was. */
    fun unparkPiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece) {
        panelLayout.unpark(piece)
        keepLayout()
        layoutChanged()
    }

    /** [piece], parked on the Tool Belt, dragged off with the finger at ([x], [y]) (dp of the interface): it follows the finger. */
    fun unparkAt(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, x: Float, y: Float) {
        panelLayout.unparkAt(piece, x, y, io.github.artcraftandroid.procraft.ui.FloatingGrabY)
        layoutChanged()
    }

    /** The floating windows in the order they are drawn, from the bottom up. */
    fun pieceOrder(): List<io.github.artcraftandroid.procraft.core.LayoutPiece> = layoutChanges.let { panelLayout.order() }

    /** The sizes told the layout, so the same size tells nothing. */
    private val pieceSizesTold = mutableMapOf<io.github.artcraftandroid.procraft.core.LayoutPiece, Pair<Float, Float>>()

    /** How big [piece] is as it is laid out now ([width] by [height], its own dp): for one that isn't sized. */
    fun tellPieceSize(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, width: Float, height: Float) {
        val now = width to height
        if (pieceSizesTold[piece] == now) return
        pieceSizesTold[piece] = now
        panelLayout.setSize(piece, width, height)
        layoutChanged()
    }

    /** The layout's piece for a panel that may float from its button, if it is one. */
    private fun floatingPieceOf(p: Panel): io.github.artcraftandroid.procraft.core.LayoutPiece? = when (p) {
        Panel.LAYERS -> io.github.artcraftandroid.procraft.core.LayoutPiece.LAYERS
        Panel.BRUSHES -> io.github.artcraftandroid.procraft.core.LayoutPiece.BRUSHES
        Panel.ACTIONS -> io.github.artcraftandroid.procraft.core.LayoutPiece.ACTIONS
        Panel.ADJUSTMENTS -> io.github.artcraftandroid.procraft.core.LayoutPiece.ADJUSTMENTS
        else -> null
    }

    /**
     * The interface's bars as Edit layout moves them (the top bar's halves and the side bar), the core's to work out,
     * each kept for each way the screen turns. While no plugin lets the bars be moved they show where they always do.
     */
    val barLayout: io.github.artcraftandroid.procraft.core.BarLayout = io.github.artcraftandroid.procraft.core.BarLayout().also { bars ->
        interfacePrefs.getString(io.github.artcraftandroid.procraft.core.barLayoutKey(), null)?.let { bars.readKept(it) }
    }

    /** Goes up as a bar moves: what shows the bars reads it, to show them again. */
    var barChanges by androidx.compose.runtime.mutableIntStateOf(0)
        private set

    /** Edit layout is on: the bars show handles, and move. */
    var editingLayout by mutableStateOf(false)
        private set

    /** Where [bar] shows while Edit layout moved it (dp of the interface), while a plugin lets the bars be moved; else none: where it always is. */
    fun barMoved(bar: io.github.artcraftandroid.procraft.core.LayoutBar): io.github.artcraftandroid.procraft.core.BarPlace? =
        barChanges.let { if (layoutLook.edit && barLayout.isMoved(bar)) barLayout.shown(bar) else null }

    /** Which sides of [bar] lie against the window's edges where it shows now, as it is dragged too: square there, round elsewhere. */
    fun barTouching(bar: io.github.artcraftandroid.procraft.core.LayoutBar): io.github.artcraftandroid.procraft.core.BarSides? =
        barChanges.let { barLayout.touching(bar) }

    /** Collapse to edge: [bar] collapsed into its side (the side, its tab there, how far it slid), while it is. */
    fun barCollapsed(bar: io.github.artcraftandroid.procraft.core.LayoutBar): io.github.artcraftandroid.procraft.core.EdgeCollapse? = barChanges.let { barLayout.collapsed(bar) }

    /** Where [bar] goes when it collapses, collapsed or not (to slide it there and back); none while it can't. */
    fun barCollapsePlace(bar: io.github.artcraftandroid.procraft.core.LayoutBar): io.github.artcraftandroid.procraft.core.EdgeCollapse? = barChanges.let { barLayout.collapsePlace(bar) }

    /** Where [bar]'s collapse button goes, while it has one (dp of the interface). */
    fun barCollapseButton(bar: io.github.artcraftandroid.procraft.core.LayoutBar): io.github.artcraftandroid.procraft.core.LayoutRect? = barChanges.let { barLayout.collapseButton(bar) }

    /** [bar] collapsed into its side, or brought back out, kept. */
    fun collapseBar(bar: io.github.artcraftandroid.procraft.core.LayoutBar, collapsed: Boolean) {
        if (barLayout.setCollapsed(bar, collapsed)) keepBars()
        barChanges++
    }

    /** A drag from collapsed [bar]'s tab, ([dx], [dy]) so far: out of the side far enough, it comes back out. */
    fun pullBarTab(bar: io.github.artcraftandroid.procraft.core.LayoutBar, dx: Float, dy: Float) {
        if (barLayout.pullTab(bar, dx, dy)) {
            keepBars()
            barChanges++
        }
    }

    /** [piece]'s window collapsed into its side, while it is. */
    fun pieceCollapsed(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): io.github.artcraftandroid.procraft.core.EdgeCollapse? = layoutChanges.let { panelLayout.pieceCollapsed(piece) }

    /** Where [piece]'s window goes when it collapses, collapsed or not; none while it can't. */
    fun pieceCollapsePlace(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): io.github.artcraftandroid.procraft.core.EdgeCollapse? = layoutChanges.let { panelLayout.pieceCollapsePlace(piece) }

    /** The side [piece]'s window goes into at its collapse button, while it may. */
    fun pieceCollapseEdge(piece: io.github.artcraftandroid.procraft.core.LayoutPiece): io.github.artcraftandroid.procraft.core.WindowEdge? = layoutChanges.let { panelLayout.pieceCollapseEdge(piece) }

    /** [piece]'s window collapsed into its side, or brought back out, kept. */
    fun collapsePiece(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, collapsed: Boolean) {
        if (panelLayout.setPieceCollapsed(piece, collapsed)) keepLayout()
        layoutChanged()
    }

    /** A drag from collapsed [piece]'s tab, ([dx], [dy]) so far: out of the side far enough, it comes back out. */
    fun pullPieceTab(piece: io.github.artcraftandroid.procraft.core.LayoutPiece, dx: Float, dy: Float) {
        if (panelLayout.pullPieceTab(piece, dx, dy)) {
            keepLayout()
            layoutChanged()
        }
    }

    /** Whether any bar or window is collapsed into its side. */
    fun anyCollapsed(): Boolean = barChanges.let { layoutChanges.let { barLayout.anyCollapsed() || panelLayout.anyCollapsed() } }

    /** Collapse All ([collapsed]) or Open All: every bar and window against a side, kept. */
    fun collapseAll(collapsed: Boolean) {
        if (barLayout.setAllCollapsed(collapsed)) keepBars()
        barChanges++
        if (panelLayout.setAllCollapsed(collapsed)) keepLayout()
        layoutChanged()
    }

    /** Where [bar] shows now, moved or not (dp of the interface). */
    fun barShown(bar: io.github.artcraftandroid.procraft.core.LayoutBar): io.github.artcraftandroid.procraft.core.BarPlace? =
        barChanges.let { barMoved(bar) ?: barLayout.shown(bar) }

    /** The window ([width] by [height], dp of the interface), and [bar] where it always is: [own], [length] along it and [thickness] across. */
    fun tellBar(width: Float, height: Float, bar: io.github.artcraftandroid.procraft.core.LayoutBar, own: io.github.artcraftandroid.procraft.core.BarPlace, length: Float, thickness: Float) {
        val landscape = width >= height
        barLayout.setWindow(width, height, layoutLook.snap.coerceAtLeast(EDIT_SNAP))
        barLayout.setCollapsing(layoutLook.collapse)
        barLayout.setBar(bar, own, length, thickness)
        // where it always is changed (the side bar laid out again after Reset, say): its handle goes there too
        val told = Triple(own, length, thickness)
        if (barsTold[bar] != told) {
            barsTold[bar] = told
            barChanges++
        }
        // turned, the bars moved the other way show
        if (landscape != barsLandscape) {
            barsLandscape = landscape
            barChanges++
        }
    }

    private var barsLandscape: Boolean? = null

    /** What each bar was last told as where it always is. */
    private val barsTold = mutableMapOf<io.github.artcraftandroid.procraft.core.LayoutBar, Triple<io.github.artcraftandroid.procraft.core.BarPlace, Float, Float>>()

    /** Edit layout on (from the Canvas tab): the panels close, and the bars show handles. */
    fun startEditLayout() {
        closePanels()
        barLayout.setEditing(true)
        editingLayout = true
    }

    /** Edit layout's Done: the bars stay where they are, kept. */
    fun doneEditLayout() {
        barLayout.setEditing(false)
        editingLayout = false
        keepBars()
    }

    /** Edit layout's Reset: every bar back where it always is. */
    fun resetLayout() {
        barLayout.reset()
        keepBars()
        barChanges++
    }

    /** [bar]'s handle pressed, while editing. */
    fun holdBar(bar: io.github.artcraftandroid.procraft.core.LayoutBar, x: Float, y: Float) {
        barPressed = androidx.compose.ui.geometry.Offset(x, y)
        barLayout.hold(bar, x, y)
    }

    /** Where the bar held was pressed (dp of the interface). */
    private var barPressed = androidx.compose.ui.geometry.Offset.Zero

    /**
     * The bar held dragged ([dx], [dy]) all told since it was pressed (dp of the interface): the finger's place, which
     * decides whether it stands upright and against which side.
     */
    fun dragBar(dx: Float, dy: Float) {
        barLayout.drag(barPressed.x + dx, barPressed.y + dy)
        barChanges++
    }

    /** The bar held let go, kept where it is. */
    fun letGoBar() {
        if (barLayout.letGo()) keepBars()
        barChanges++
    }

    private fun keepBars() {
        interfacePrefs.edit().putString(io.github.artcraftandroid.procraft.core.barLayoutKey(), barLayout.kept()).apply()
    }

    /** Edit layout's named layouts: the bars' and the floating panels' places saved under names of the painter's. */
    val namedLayouts: io.github.artcraftandroid.procraft.core.NamedLayouts = io.github.artcraftandroid.procraft.core.NamedLayouts().also { named ->
        interfacePrefs.getString(io.github.artcraftandroid.procraft.core.namedLayoutsKey(), null)?.let { named.readKept(it) }
    }

    /** Goes up as the named layouts change: what lists them reads it. */
    var namedChanges by androidx.compose.runtime.mutableIntStateOf(0)
        private set

    /** The named layouts' names, and the one last saved or chosen. */
    fun layoutNames(): List<String> = namedChanges.let { namedLayouts.names() }

    fun chosenLayout(): String? = namedChanges.let { namedLayouts.chosen() }

    /** A name for a layout saved now. */
    fun nextLayoutName(): String = namedLayouts.nextName()

    private fun keepNamed() {
        interfacePrefs.edit().putString(io.github.artcraftandroid.procraft.core.namedLayoutsKey(), namedLayouts.kept()).apply()
        namedChanges++
    }

    /** The bars and panels where they are now, saved as [name] (in place of one of that name). */
    fun saveLayout(name: String) {
        if (namedLayouts.save(name, barLayout, panelLayout) != null) keepNamed()
    }

    /** The layout named [name] brought back: the bars and panels where it had them, kept. */
    fun chooseLayout(name: String) {
        if (!namedLayouts.choose(name, barLayout, panelLayout)) return
        keepNamed()
        keepBars()
        barChanges++
        keepLayout()
        layoutChanged()
    }

    fun renameLayout(from: String, to: String) {
        if (namedLayouts.rename(from, to) != null) keepNamed()
    }

    fun deleteLayout(name: String) {
        if (namedLayouts.delete(name)) keepNamed()
    }

    /** The colour panel's grabber dragged out to [at] (window pixels), the window's grabber [grab] under it. */
    fun undockColours(at: Offset, grab: Offset) {
        if (!layoutLook.on) {
            floatingColorsAt = at - grab
            return
        }
        val piece = io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS
        if (panelLayout.holding() != piece) {
            val k = io.github.artcraftandroid.procraft.ui.Pc.partScale(io.github.artcraftandroid.procraft.core.InterfacePart.FLOATING)
            panelLayout.openAt(piece, at.x / density, at.y / density, grab.y / density / k)
        } else {
            panelLayout.drag(at.x / density, at.y / density)
        }
        layoutChanged()
    }

    /** The floating colour panel's grabber pressed: it moves with the finger until let go. */
    fun holdColours() {
        if (layoutLook.on) panelLayout.hold(io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS, false, 0f, 0f)
    }

    /** The floating colour panel dragged by its grabber, [total] all told since it was pressed, [delta] since last (window pixels). */
    fun moveColours(total: Offset, delta: Offset) {
        if (!layoutLook.on) {
            floatingColorsAt = (floatingColorsAt ?: Offset.Zero) + delta
            return
        }
        panelLayout.drag(total.x / density, total.y / density)
        layoutChanged()
    }

    /** The colour panel's grabber let go (dragged out of its place, or moving its window): kept where it is. */
    fun letGoColours() {
        if (layoutLook.on && panelLayout.letGo()) keepLayout()
        layoutChanged()
    }

    /** The floating colour panel closed: kept closed where it was, while the layout keeps it. */
    fun closeColours() {
        floatingColorsAt = null
        if (layoutLook.on) {
            panelLayout.close(io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS)
            keepLayout()
            layoutChanged()
        }
    }

    init { followLayout() }

    /** The panel just closed fades away (an adjustment picked from its list) instead of going at once. */
    var panelFading by mutableStateOf(false)

    var layers by mutableStateOf<List<LayerInfo>>(emptyList())
        private set
    var background by mutableStateOf(BackgroundInfo(1f, 1f, 1f, true))
        private set
    var canUndo by mutableStateOf(false)
        private set
    var canRedo by mutableStateOf(false)
        private set
    val thumbnails = mutableStateMapOf<ULong, ImageBitmap>()
    /** The pixels' version each thumbnail was read at: it is read again only once its layer's is new. */
    private val thumbnailVersions = HashMap<ULong, ULong>()

    var brushSets by mutableStateOf<List<BrushSetInfo>>(emptyList())
        private set
    var currentBrush by mutableStateOf<BrushInfo?>(null)
        private set
    var shownSet by mutableStateOf(0)
        private set
    /** The Recent set: the pinned brushes, then those last painted with, the latest first. */
    var recentBrushes by mutableStateOf<List<RecentBrush>>(emptyList())
        private set
    /** A brush found from the Recent set ("set-index"), which its own set scrolls to. */
    var foundBrush by mutableStateOf<String?>(null)
    val previews = mutableStateMapOf<String, ImageBitmap>()

    /**
     * The sample strokes in [previews], the last drawn last: past [previewsMost] (by the device's
     * memory and what it has available as each is kept, see [previewBitmapsKept]) the first go, a row
     * showing one drawing it again from the core's packed copy. Kept all, every set looked through
     * held some 100 MB of pictures.
     */
    private val previewOrder = ArrayDeque<String>()

    private fun previewsMost(): Int {
        val memory = android.app.ActivityManager.MemoryInfo()
        getApplication<Application>().getSystemService(android.app.ActivityManager::class.java)?.getMemoryInfo(memory)
        return previewBitmapsKept(memory.totalMem, memory.availMem)
    }

    /** Each kept sample stroke's look (the core's brushPreviewLook): the next artwork's library keeps those whose brush still looks so. */
    private val previewLooks = HashMap<String, ULong?>()

    /** [bitmap] kept as brush [key]'s sample stroke (drawn for [look]), the oldest let go past the most kept. */
    private fun keepPreview(key: String, bitmap: ImageBitmap, shaded: Boolean, look: ULong?) {
        shadedNames[key] = shaded
        previews[key] = bitmap
        previewLooks[key] = look
        previewOrder.remove(key)
        previewOrder.addLast(key)
        val most = previewsMost()
        while (previewOrder.size > most) {
            val old = previewOrder.removeFirst()
            previews.remove(old)
            shadedNames.remove(old)
            previewLooks.remove(old)
        }
    }

    /**
     * Another artwork opened on [s]: the library's sample strokes stay for the brushes that look as they did (a place may
     * hold another brush now, brushes brought in meanwhile), the rest let go; those kept show at once, none drawn again.
     * Each opening let them all go, and the library filled every row in again.
     */
    private fun keepPreviewsStillLooking(s: CanvasSession) {
        // (those still being made were asked of the artwork before)
        previewRound++
        val kept = HashMap(previewLooks)
        val pictures = HashMap(previews)
        if (kept.isEmpty()) return letGoOfPreviews()
        viewModelScope.launch {
            val now = withContext(Dispatchers.Default) {
                kept.keys.associateWith { key ->
                    pickedPlace(key)?.let { (set, index) -> runCatching { s.brushPreviewLook(set, index) }.getOrNull() }
                }
            }
            if (session !== s) return@launch
            for (key in previewsLookingOtherwise(kept, now)) {
                // (one made again meanwhile stays)
                if (previews[key] !== pictures[key]) continue
                previews.remove(key)
                shadedNames.remove(key)
                previewOrder.remove(key)
                previewLooks.remove(key)
            }
        }
    }

    /** Every sample stroke let go (the system short of memory, or the library changed): rows showing draw theirs again. */
    fun letGoOfPreviews() {
        previews.clear()
        shadedNames.clear()
        previewOrder.clear()
        previewLooks.clear()
    }

    /**
     * The library closed, its lists standing as [scroll] says (kept for when it opens again on the same set): the core
     * lets go of the canvas its sample strokes are drawn on (100 MB and more of the GPU's memory after a heavy set),
     * made again for the next. The pictures stay, so it opens again at once.
     */
    fun libraryClosed(scroll: io.github.artcraftandroid.procraft.core.LibraryScroll?) {
        val s = session ?: return
        scroll?.let { s.libraryClosed(it) }
        // in the log with the core's own (#526): whether the library's pictures were what the memory went to
        val memory = android.app.ActivityManager.MemoryInfo()
        getApplication<Application>().getSystemService(android.app.ActivityManager::class.java)?.getMemoryInfo(memory)
        val held = previews.values.sumOf { it.width.toLong() * it.height * 4 }
        AppLog.i(
            "ProCraft",
            "the brush library closed holding ${previews.size} sample strokes as pictures (${held shr 20} MB), " +
                "${memory.availMem shr 20} MB available",
        )
        viewModelScope.launch(Dispatchers.Default) { s.letGoOfPreviews() }
    }

    /**
     * Where the library's lists start as it opens: as they stood when it last closed, if it closed on the set it
     * shows now; else none, and the shown set and the brush in use are scrolled into sight.
     */
    fun libraryStart(): io.github.artcraftandroid.procraft.core.LibraryScroll? = session?.libraryOpens(shownSet)

    /** Counts the library's changes: a sample stroke asked for before the last one isn't kept. */
    var previewRound by androidx.compose.runtime.mutableIntStateOf(0)
        private set

    /** Previews whose stroke runs under the brush's name: the name then sits on a dark pill. */
    val shadedNames = mutableStateMapOf<String, Boolean>()

    /** The drawing guide, its editor open, and symmetry's options open. */
    var guide by mutableStateOf<GuideInfo?>(null)
        private set
    var guideEditing by mutableStateOf(false)
        private set
    var symmetryOptionsOpen by mutableStateOf(false)

    /**
     * What was last copied or cut, for pasting (in this artwork or another), kept as it is; it goes
     * on the system's clipboard too, in place of what that held, as a picture other apps paste.
     */
    private var clipboard: io.github.artcraftandroid.procraft.core.ThumbnailImage? = null
        set(v) {
            // when something new was cut or copied here, against the system's clipboard
            if (v !== field) {
                clipboardAt = System.currentTimeMillis()
                v?.let(::putOnSystemClipboard)
            }
            field = v
        }

    /** When [clipboard] last took something new (wall clock, as the system clipboard's time is). */
    private var clipboardAt = 0L

    /** Which copy went to the system's clipboard last: one still on its way is left out once a newer one is made. */
    private var clipTurn = 0L

    /** The picture of a copy made here that the system's clipboard holds, to tell it from another app's. */
    private var clipUri: android.net.Uri? = null

    /** When the system's clipboard says the last copy put there from here went there (its clock), to tell it from another app's. */
    private var clipPutAt: Long? = null

    /** One copy at a time goes on the system's clipboard, in the order they were made. */
    private val clipWrites = Mutex()

    /** A copy the system's clipboard didn't take has been told of this run. */
    private val clipRefusedTold = TellOnce()

    /**
     * Puts [copy] (premultiplied, as kept here) on the system's clipboard in place of what it held: a
     * PNG other apps paste, its transparency kept, from the app's files, marked sensitive so keyboards
     * don't keep it in clipboards of their own (see [markedAsPictureCopy]). Made off the main thread, as
     * a big canvas takes a moment. Whatever goes wrong on the way (a picture too big to make, a
     * system that refuses it) costs only other apps' paste, told once: the copy stays here to paste.
     */
    private fun putOnSystemClipboard(copy: io.github.artcraftandroid.procraft.core.ThumbnailImage) {
        val turn = ++clipTurn
        val app = getApplication<Application>()
        // the colour profile its colours are in, which the picture carries (none if it can't be read)
        val profile = runCatching { session?.copyProfile() }.getOrNull() ?: ByteArray(0)
        viewModelScope.launch {
            clipWrites.withLock {
                if (turn != clipTurn) return@launch
                val dir = File(app.cacheDir, "exports/clipboard")
                val file = File(dir, "copy-${System.currentTimeMillis()}.png")
                val written = withContext(Dispatchers.Default) {
                    runCatching {
                        dir.mkdirs()
                        io.github.artcraftandroid.procraft.core.writeCopyPng(copy, profile, file.path)
                    }.getOrDefault(false)
                }
                // a newer copy is on its way: it goes there instead
                val superseded = turn != clipTurn
                val uri = if (written && !superseded) runCatching { androidx.core.content.FileProvider.getUriForFile(app, app.packageName + ".files", file) }.getOrNull() else null
                val board = systemClipboard
                val put = uri != null && board != null && runCatching { board.setPrimaryClip(markedAsPictureCopy(android.content.ClipData.newUri(app.contentResolver, "Picture", uri))) }.isSuccess
                if (put) {
                    clipUri = uri
                    clipPutAt = runCatching { board?.primaryClipDescription?.timestamp }.getOrNull()
                } else if (!superseded && clipRefusedTold.first()) {
                    showNotice("Copied to paste here: the system clipboard didn't take the picture.", warning = true)
                }
                // only the one on the clipboard is kept
                withContext(Dispatchers.IO) { runCatching { dir.listFiles()?.filter { if (put) it != file else it == file }?.forEach { it.delete() } } }
            }
        }
    }

    /** The system's clipboard held a picture (another app's, or one copied here before) when last looked at. */
    private var systemPicture = false

    /** Paste has something to take: a copy made here, or a picture on the system's clipboard. */
    var canPaste by mutableStateOf(false)
        private set

    private fun offerPaste() {
        canPaste = clipboard != null || systemPicture
    }

    /**
     * Looks again whether the system's clipboard holds a picture, by the kinds of thing it says it
     * holds: nothing is read from it, so the system doesn't tell the user it was.
     */
    fun lookAtSystemClipboard() {
        val kinds = runCatching { systemClipboard?.primaryClipDescription }.getOrNull()
        systemPicture = kinds != null && isPicture(kinds)
        offerPaste()
    }

    private val clipChanged = android.content.ClipboardManager.OnPrimaryClipChangedListener {
        lookAtSystemClipboard()
        if (clipboardRowWanted) lookForClipboardPicture()
    }

    /** A picture on the system's clipboard, as the New canvas list's Clipboard row offers it: its size as an artwork, and its profile. */
    data class ClipboardPicture(val width: Int, val height: Int, val p3: Boolean)

    /** The picture the New canvas list's Clipboard row makes an artwork of, while the list is open (none: no row). */
    var clipboardPicture by mutableStateOf<ClipboardPicture?>(null)
        private set
    private var clipboardPictureUri: android.net.Uri? = null

    /** The New canvas list is open: its Clipboard row follows the system's clipboard. */
    private var clipboardRowWanted = false

    /**
     * The New canvas list opened ([open]) or closed: open, it looks for a picture on the system's
     * clipboard for its Clipboard row, and again whenever the clipboard changes.
     */
    fun newCanvasListShown(open: Boolean) {
        clipboardRowWanted = open
        if (open) lookForClipboardPicture() else clipboardPicture = null
    }

    /**
     * Looks for a picture on the system's clipboard for the Clipboard row: only when the clipboard
     * says it holds one, and a copy made here read from its own file (another app's picture is read
     * from the clipboard, which the system may tell the user of). Its size is the artwork's, shrunk
     * as a big picture coming in is.
     */
    private fun lookForClipboardPicture() {
        val kinds = runCatching { systemClipboard?.primaryClipDescription }.getOrNull()
        if (kinds == null || !isPicture(kinds)) {
            clipboardPicture = null
            clipboardPictureUri = null
            return
        }
        viewModelScope.launch {
            val uri = if (clipIsOwnCopy(kinds.timestamp, clipPutAt) && clipUri != null) {
                clipUri
            } else {
                runCatching { systemClipboard?.primaryClip }.getOrNull()?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
            }
            val found = uri?.let { u -> withContext(Dispatchers.IO) { pictureComingIn(u) } }
            if (!clipboardRowWanted) return@launch
            clipboardPicture = found
            clipboardPictureUri = uri.takeIf { found != null }
        }
    }

    /** The picture at [uri] as it would come in as an artwork: its size (a big one shrunk by halves) and profile; none if it can't be read. */
    private fun pictureComingIn(uri: android.net.Uri): ClipboardPicture? = runCatching {
        val resolver = getApplication<Application>().contentResolver
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val p3 = bounds.outColorSpace == android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.DISPLAY_P3)
        val sample = halvingsToFit(bounds.outWidth, bounds.outHeight, MAX_PICTURE)
        if (sample == 1) return ClipboardPicture(bounds.outWidth, bounds.outHeight, p3)
        // the decoder's own size for it, shrunk
        val sampled = BitmapFactory.Options().apply {
            inJustDecodeBounds = true
            inSampleSize = sample
        }
        resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, sampled) }
        ClipboardPicture(sampled.outWidth.coerceAtLeast(1), sampled.outHeight.coerceAtLeast(1), p3)
    }.getOrNull()

    /** The New canvas list's Clipboard row: a new artwork of the picture on the system's clipboard, as a picture file brought in makes one. */
    fun newFromClipboard() {
        val uri = clipboardPictureUri ?: return
        newFromPicture(uri)
    }

    init {
        runCatching { systemClipboard?.addPrimaryClipChangedListener(clipChanged) }
    }

    /** The shape the last stroke snapped to (drawn and held), and whether its handles are shown. */
    var quickShape by mutableStateOf<QuickShapeInfo?>(null)
        private set
    private var quickShapeEditingShown by mutableStateOf(false)
    var quickShapeEditing: Boolean
        get() = quickShapeEditingShown
        set(value) {
            quickShapeEditingShown = value
            session?.setShapeEditing(value)
        }

    /** The brush studio: open, the tab shown, the brush's name, its controls' values, curve and sample stroke. */
    var studioOpen by mutableStateOf(false)
        private set

    /**
     * The drawing pad's surface has drawn: until then the pad is covered, since its surface punches
     * through to the canvas's until it has a frame of its own.
     */
    var padShown by mutableStateOf(false)

    /** The brush studio's open page, whichever brush it opens on, kept from one session to the next. */
    private var studioTabState by mutableStateOf(interfacePrefs.getInt(STUDIO_TAB, 0))
    var studioTab: Int
        get() = studioTabState
        set(tab) {
            studioTabState = tab
            interfacePrefs.edit().putInt(STUDIO_TAB, tab).apply()
        }
    var studioName by mutableStateOf("")
        private set
    private val studioValues = StudioValues()
    var studioCurve by mutableStateOf(listOf(Offset(0f, 0f), Offset(1f, 1f)))
        private set
    var studioPreview by mutableStateOf<ImageBitmap?>(null)
        private set
    private var studioPreviewJob: Job? = null
    /** The studio's drawing pad, the colour it paints in (an index into [PAD_COLORS]), and its settings popover. */
    var pad: CanvasSession? = null
        private set
    /** Which pad view's surface the pad draws into (see [io.github.artcraftandroid.procraft.canvas.padToDetach]). */
    var padHolder: Any? = null
    var padColor by mutableStateOf(PAD_WHITE)
        private set
    var padMenuOpen by mutableStateOf(false)
    /** Where the pad's Drawing Pad button's middle is across the window (pixels): its menu opens under it. */
    var padButtonCentre by mutableStateOf(0f)
    val blendModeList: List<BlendModeInfo> = blendModes()
    /** The modes a brush and its burnt edges blend by, as the studio lists them (the layers' and behind). */
    val brushBlendModeList: List<BlendModeInfo> = brushBlendModes()
    /** The modes a brush's grain blends by, as the studio lists them. */
    val grainBlendModeList: List<BlendModeInfo> = grainBlendModes()
    val combineBlendModeList: List<BlendModeInfo> = io.github.artcraftandroid.procraft.core.combineBlendModes()

    init {
        refreshGallery()
        // artworks kept that the gallery can't show (a newer version's, or damaged) are told once
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { store.takeUnreadableSaid() }.getOrNull() }?.let { message = it }
        }
        // (nothing is being saved yet as the app starts)
        viewModelScope.launch { bringIn() }
        // the GPU made while the gallery shows, so the first artwork opens at once
        viewModelScope.launch(Dispatchers.Default) { io.github.artcraftandroid.procraft.core.warmGpu() }
        // and the brushes read (with many imported, reading them took seconds at each open)
        viewModelScope.launch(Dispatchers.IO) { io.github.artcraftandroid.procraft.core.prepareBrushes(brushesDir.path) }
    }

    // ---- gallery ----

    /** Where new artworks go: the stack open, or the gallery. */
    private val galleryDir get() = openStack?.dir ?: store.root

    /**
     * The gallery shows: what a plugin brings in from its folder comes in (once what is being saved
     * is kept, off the main thread), and the gallery is read again if anything came; a folder out of
     * reach is told once. With no plugin bringing anything in, nothing happens.
     */
    fun galleryOpened() {
        viewModelScope.launch {
            while (closingSaves.get() > 0) kotlinx.coroutines.delay(100)
            bringIn()
        }
    }

    /** What a plugin brings in from its folder, brought in now (see [galleryOpened]). */
    private suspend fun bringIn() {
        val brought = withContext(Dispatchers.IO) {
            runCatching { store.bringIn(plugins) }.onFailure { AppLog.e(TAG, "bringing artworks in from a folder", it) }.getOrNull()
        } ?: return
        if (brought.added + brought.updated + brought.copies > 0u) {
            galleryVersion++
            refreshGallery()
        }
        brought.notice?.let { message = it }
    }

    fun refreshGallery() {
        viewModelScope.launch {
            val stack = openStack
            val entries = withContext(Dispatchers.IO) { store.list(stack?.dir ?: store.root) }
            galleryEntries = entries
            artworks = entries.filterIsInstance<Artwork>()
            // an emptied stack closes
            if (stack != null && entries.isEmpty()) {
                openStack = null
                refreshGallery()
            }
        }
        // the home screen's widget shows the artwork worked on last
        viewModelScope.launch(Dispatchers.IO) { io.github.artcraftandroid.procraft.gallery.RecentArtworkWidget.refresh(getApplication<Application>()) }
    }

    fun showStack(s: io.github.artcraftandroid.procraft.gallery.Stack?) {
        openStack = s
        refreshGallery()
    }

    /**
     * Select's picked [entries] (artworks and stacks) put together in one stack where the first
     * was: the first stack picked takes in the rest; with none picked, a new stack.
     */
    fun stackPicked(entries: List<io.github.artcraftandroid.procraft.gallery.GalleryEntry>) {
        if (entries.size < 2 || openStack != null) return
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.stackPicked(entries) }
            refreshGallery()
        }
    }

    /** Each of [entries] duplicated right after itself (a stack with a copy of each of its artworks), one after another. */
    fun duplicateEntries(entries: List<io.github.artcraftandroid.procraft.gallery.GalleryEntry>) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                for (e in entries) {
                    when (e) {
                        is Artwork -> store.duplicate(e)
                        is io.github.artcraftandroid.procraft.gallery.Stack -> store.duplicateStack(e)
                    }
                }
            }
            refreshGallery()
        }
    }

    /** [entries] deleted, a stack with every artwork in it (Delete asks first). */
    fun deleteEntries(entries: List<io.github.artcraftandroid.procraft.gallery.GalleryEntry>) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                for (e in entries) {
                    when (e) {
                        is Artwork -> store.delete(e)
                        is io.github.artcraftandroid.procraft.gallery.Stack -> store.deleteStack(e)
                    }
                }
            }
            refreshGallery()
        }
    }

    fun renameStack(s: io.github.artcraftandroid.procraft.gallery.Stack, name: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.renameStack(s, name) }
            if (openStack?.dir == s.dir) openStack = s.copy(name = name.trim().ifEmpty { "Stack" })
            refreshGallery()
        }
    }

    private val presetPrefs = app.getSharedPreferences("canvas_presets", android.content.Context.MODE_PRIVATE)

    /** The New canvas list under the screen's size: the standard presets, then those made since. */
    var canvasPresets by mutableStateOf(readPresets())
        private set

    /** Custom Canvas is open, on a new preset or on [editingPreset]. */
    var customCanvasOpen by mutableStateOf(false)
        private set

    /** The preset Custom Canvas edits (its place in [canvasPresets]); null for a new one. */
    var editingPreset by mutableStateOf<Int?>(null)
        private set

    private fun readPresets(): List<CanvasPreset> = CanvasPreset.fromJson(presetPrefs.getString(PRESETS, null))

    private fun savePresets(list: List<CanvasPreset>) {
        canvasPresets = list
        presetPrefs.edit().putString(PRESETS, CanvasPreset.toJson(list)).apply()
    }

    /** Opens Custom Canvas on the preset at [index], or on a new one. */
    fun openCustomCanvas(index: Int? = null) {
        editingPreset = index?.takeIf { it in canvasPresets.indices }
        customCanvasOpen = true
    }

    fun closeCustomCanvas() {
        customCanvasOpen = false
        editingPreset = null
    }

    /**
     * Custom Canvas's Done: an edited preset is saved in its place; a new one goes at the end of
     * the list and is made into an artwork. True if an artwork was made.
     */
    fun finishCustomCanvas(p: CanvasPreset): Boolean {
        val index = editingPreset
        closeCustomCanvas()
        if (index != null && index in canvasPresets.indices) {
            savePresets(canvasPresets.toMutableList().also { it[index] = p })
            return false
        }
        savePresets(canvasPresets + p)
        // the next new one opens as this one is
        presetPrefs.edit().putString(CUSTOM_LAST, io.github.artcraftandroid.procraft.core.customCanvasKept(p.core())).apply()
        newPresetArtwork(p)
        return true
    }

    /** What Custom Canvas opens with for a new canvas: the size, DPI and profile of the last made there (the shared core decides). */
    fun customCanvasStart(): CanvasPreset = CanvasPreset.from(io.github.artcraftandroid.procraft.core.customCanvasStart(presetPrefs.getString(CUSTOM_LAST, null)))

    fun deletePreset(index: Int) {
        if (index in canvasPresets.indices) savePresets(canvasPresets.filterIndexed { i, _ -> i != index })
    }

    /** A new artwork made as preset [p] says, opened on the canvas. */
    fun newPresetArtwork(p: CanvasPreset) {
        if (opening || session != null) return
        opening = true
        val rgb = listOf(((p.background shr 16) and 255) / 255f, ((p.background shr 8) and 255) / 255f, (p.background and 255) / 255f)
        viewModelScope.launch {
            val s = withContext(Dispatchers.IO) {
                CanvasSession.newCustom(p.width.toUInt(), p.height.toUInt(), p.dpi, rgb, !p.backgroundHidden, "Untitled Artwork").also {
                    it.madeWithScreenTurned(screenTurns().toUInt())
                    it.setNewProfile(p.profile)
                    loadBrushes(it)
                }
            }
            opening = false
            start(s, store.newFolder(galleryDir), brushesLoaded = true)
            timeLapse?.settings = p.timeLapse
            startedNew()
        }
    }

    /**
     * How far (quarter turns clockwise) the screen is turned now from upright, held as a portrait
     * screen is: a new canvas is made so (its brushes' shapes lie as that upright screen has them).
     * A screen whose own way is landscape counts as an upright one turned back a quarter turn.
     */
    private fun screenTurns(): Int {
        val display = getApplication<Application>().getSystemService(android.hardware.display.DisplayManager::class.java)
            ?.getDisplay(android.view.Display.DEFAULT_DISPLAY) ?: return 0
        val turned = (4 - display.rotation.coerceIn(0, 3)) % 4
        val mode = display.mode
        val ownWayPortrait = mode.physicalWidth <= mode.physicalHeight
        return if (ownWayPortrait) turned else (turned + 3) % 4
    }

    /** Says the canvas holds no more layers, and how many it holds. */
    private fun noRoom(): String {
        val (w, h) = canvasSize()
        return "This canvas holds at most ${layersFor(w, h)} layers."
    }

    /** The layers a canvas [width] × [height] holds on this device (the core's cap). */
    fun layersFor(width: Int, height: Int): Int =
        io.github.artcraftandroid.procraft.core.layersFor(width.coerceAtLeast(1).toUInt(), height.coerceAtLeast(1).toUInt())
            .coerceAtMost(Int.MAX_VALUE.toUInt()).toInt()

    /** A new artwork of `width` × `height` pixels (the screen's size), in Display P3, opened on the canvas; of a plugin's [kind] (`<id>.<key>`), its plugin keeping it. */
    fun newArtwork(width: Int, height: Int, kind: String? = null) {
        if (opening || session != null) return
        opening = true
        viewModelScope.launch {
            val s = withContext(Dispatchers.IO) {
                val made = CanvasSession(width.coerceAtLeast(1).toUInt(), height.coerceAtLeast(1).toUInt()).also {
                    it.madeWithScreenTurned(screenTurns().toUInt())
                    it.setNewProfile(io.github.artcraftandroid.procraft.gallery.CanvasPreset.P3)
                    loadBrushes(it)
                }
                if (kind == null) {
                    made
                } else {
                    val canvas = plugins.openCanvas(kind, width.coerceAtLeast(1).toUInt(), height.coerceAtLeast(1).toUInt(), null)
                    made.takeIf { canvas != null && it.attachPluginCanvas(kind, canvas) }
                }
            }
            opening = false
            if (s == null) {
                message = "The plugin couldn't make this artwork."
                return@launch
            }
            start(s, store.newFolder(galleryDir), brushesLoaded = true)
            startedNew()
        }
    }

    // the app's own settings (the settings page beside the canvas): read when the app comes back

    /** An artwork is kept turned as its canvas was left (to the nearest quarter turn), and opens so. */
    var orientationMemory = interfacePrefs.getBoolean(ORIENTATION_MEMORY, true)
        private set

    /** Fitting the canvas keeps it clear of the top bar and the sidebar. */
    var fitInside = interfacePrefs.getBoolean(FIT_INSIDE, false)
        private set

    /** New artworks don't record their time-lapse. */
    var timeLapseDisabled = interfacePrefs.getBoolean(NO_TIME_LAPSE, false)
        private set

    /** Accessibility: the colour named in a message as it changes, and clicks for actions. */
    var colorNames = interfacePrefs.getBoolean(COLOR_NAMES, false)
        private set
    var feedbackSounds = interfacePrefs.getBoolean(FEEDBACK_SOUNDS, false)
        private set

    /** Accessibility: a floating bar standing in for gestures that need more than one finger. */
    var singleTouchCompanion by mutableStateOf(interfacePrefs.getBoolean(SINGLE_TOUCH_COMPANION, false))
        private set

    /** Accessibility: a tap lands where the finger first touched, even if it drifts before lifting. */
    var tapAssistance = interfacePrefs.getBoolean(TAP_ASSISTANCE, false)
        private set

    /** The companion's one-finger mode: a finger dragged on the canvas zooms it, or moves it. */
    enum class CompanionMode { NONE, ZOOM, MOVE }

    var companionMode by mutableStateOf(CompanionMode.NONE)
        private set

    fun toggleCompanionMode(m: CompanionMode) {
        feedback()
        companionMode = if (companionMode == m) CompanionMode.NONE else m
    }

    fun readAppSettings() {
        colorNames = interfacePrefs.getBoolean(COLOR_NAMES, false)
        feedbackSounds = interfacePrefs.getBoolean(FEEDBACK_SOUNDS, false)
        singleTouchCompanion = interfacePrefs.getBoolean(SINGLE_TOUCH_COMPANION, false)
        tapAssistance = interfacePrefs.getBoolean(TAP_ASSISTANCE, false)
        if (!singleTouchCompanion) companionMode = CompanionMode.NONE
        orientationMemory = interfacePrefs.getBoolean(ORIENTATION_MEMORY, true)
        fitInside = interfacePrefs.getBoolean(FIT_INSIDE, false)
        timeLapseDisabled = interfacePrefs.getBoolean(NO_TIME_LAPSE, false)
        session?.let(::applyAppSettings)
        applyFitInsets()
    }

    /** The settings the canvas itself keeps: simplified undos, paint kept off the canvas, the speed distance, wide colour and orientation memory. */
    private fun applyAppSettings(s: CanvasSession) {
        s.setOrientationMemory(orientationMemory)
        s.setSimplifiedUndos(interfacePrefs.getBoolean(SIMPLIFIED_UNDOS, true))
        s.setKeepOffCanvasPaint(interfacePrefs.getBoolean(KEEP_OFF_CANVAS, false))
        s.setSpeedDistance(interfacePrefs.getFloat(SPEED_DISTANCE, 1f))
        s.setWideColour(wideColorAllowed())
        refreshWideColor(s)
    }

    /** Whether a canvas may show in wide colour: the screen takes it and Wide Color is on. */
    private fun wideColorAllowed(): Boolean =
        getApplication<Application>().resources.configuration.isScreenWideColorGamut &&
            interfacePrefs.getBoolean(WIDE_COLOR, wideColorByDefault())

    /** The window follows [s]'s canvas into wide colour and out of it. */
    private fun refreshWideColor(s: CanvasSession) {
        wideColorWindow = s.showsWideColour()
    }

    /** What fitting the canvas keeps clear of: the top bar and the sidebar, with Fit Canvas Inside Interface. */
    fun applyFitInsets() {
        val s = session ?: return
        // and what the panels docked against the edges take from the drawing area, while a plugin says they make room
        val room = panelLayout.canvasInsets()
        s.setRoomInsets(room.left * density, room.top * density, room.right * density, room.bottom * density)
        if (!fitInside) {
            s.setFitInsets(0f, 0f, 0f, 0f)
            return
        }
        val atEdge = barMoved(io.github.artcraftandroid.procraft.core.LayoutBar.SIDE_BAR) == null
        val side = if (showSideBar && atEdge) (io.github.artcraftandroid.procraft.ui.Pc.sideBarShown.value + io.github.artcraftandroid.procraft.ui.Pc.PopoverGap.value) * density else 0f
        s.setFitInsets(if (rightHanded) 0f else side, io.github.artcraftandroid.procraft.ui.Pc.barShown.value * density, if (rightHanded) side else 0f, 0f)
    }

    /** A new artwork just started: without time-lapse if it is turned off. */
    private fun startedNew() {
        if (timeLapseDisabled) changeTimeLapseRecording(false)
    }

    /** A new artwork from a photo or picture file, its size, the picture as its one layer. */
    fun newFromPicture(uri: android.net.Uri) {
        viewModelScope.launch { pictureArtwork(uri) }
    }

    /** [newFromPicture], the artwork called [title] (an imported file's name). */
    private suspend fun pictureArtwork(uri: android.net.Uri, title: String = "Untitled Artwork") {
        // in Display P3 if the picture is, else in sRGB
        val p3 = withContext(Dispatchers.IO) { pictureIsP3(uri) }
        val image = withContext(Dispatchers.IO) { decodePicture(uri, p3) }
        if (image == null) {
            message = "This picture can't be opened."
            return
        }
        val s = withContext(Dispatchers.IO) {
            CanvasSession.fromImage(image, title).also {
                if (p3) it.setNewProfile(io.github.artcraftandroid.procraft.gallery.CanvasPreset.P3)
                loadBrushes(it)
            }
        }
        start(s, store.newFolder(galleryDir), brushesLoaded = true)
        startedNew()
    }

    /** The open artwork paints on a model: one finger turns it. */
    var modelOpen by mutableStateOf(false)
        private set

    /** The model's texture sets (by material), and the one painted on: its layers show. */
    var textureSets by mutableStateOf<List<String>>(emptyList())
        private set
    var textureSet by mutableStateOf(0)
        private set

    /** The texture set painted on shows flat, as a canvas, in place of the model (Show 2D texture). */
    var modelFlat by mutableStateOf(false)
        private set

    fun changeModelFlat(on: Boolean) {
        val s = session ?: return
        s.setModelFlat(on)
        modelFlat = s.modelFlat()
    }

    /** The Lighting Studio is open over the model (Actions > 3D > Edit lighting & environment). */
    var lightingStudioOpen by mutableStateOf(false)
        private set

    /** The environment the model is lit by (an asset in environments/), how bright, and whether it shows behind. */
    var modelEnvironment by mutableStateOf(DEFAULT_ENVIRONMENT)
        private set
    var modelExposure by mutableStateOf(1f)
        private set
    var modelEnvironmentShown by mutableStateOf(true)
        private set

    /** The lights the model is lit by, as the studio shows them. */
    var modelLights by mutableStateOf<List<io.github.artcraftandroid.procraft.core.ModelLight>>(emptyList())
        private set

    /** The lighting as the studio found it, put back by Cancel. */
    private class StudioKept(val environment: String, val exposure: Float, val shown: Boolean, val lights: List<io.github.artcraftandroid.procraft.core.ModelLight>)

    private var studioKept: StudioKept? = null

    fun openLightingStudio() {
        val s = session ?: return
        if (!modelOpen || modelFlat) return
        closePanels()
        modelLights = s.modelLights()
        studioKept = StudioKept(modelEnvironment, modelExposure, modelEnvironmentShown, modelLights)
        s.setLightingStudio(true)
        lightingStudioOpen = true
    }

    /** Leaves the studio, keeping what was changed or ([keep] false) putting the lighting back. */
    fun closeLightingStudio(keep: Boolean) {
        val s = session
        if (!keep) studioKept?.let { kept ->
            if (kept.environment != modelEnvironment) chooseEnvironment(kept.environment)
            changeExposure(kept.exposure)
            changeEnvironmentShown(kept.shown)
            s?.setModelLights(kept.lights)
        }
        s?.setLightingStudio(false)
        modelLights = s?.modelLights() ?: emptyList()
        studioKept = null
        lightingStudioOpen = false
    }

    /** Adds a light above the model; at the most there can be, says so instead. */
    fun addLight() {
        val s = session ?: return
        if (!s.addModelLight()) message = "A model can have four lights at most."
        modelLights = s.modelLights()
    }

    fun duplicateLight(index: Int) {
        val s = session ?: return
        if (!s.duplicateModelLight(index.toUInt())) message = "A model can have four lights at most."
        modelLights = s.modelLights()
    }

    fun deleteLight(index: Int) {
        val s = session ?: return
        s.deleteModelLight(index.toUInt())
        modelLights = s.modelLights()
    }

    /** Light [index] changed to [light] (its colour or intensity). */
    fun changeLight(index: Int, light: io.github.artcraftandroid.procraft.core.ModelLight) {
        val s = session ?: return
        s.setModelLight(index.toUInt(), light)
        modelLights = s.modelLights()
    }

    /** The light whose cube is under window point ([x], [y]) in the studio, if one is. */
    fun lightAt(x: Float, y: Float): Int? = session?.modelLightAt(x, y)?.toInt()

    /** Light [index] in the studio: its middle on the window and how far its cube reaches (pixels). */
    fun lightOnScreen(index: Int): List<Float>? = session?.modelLightOnScreen(index.toUInt())

    fun moveLight(index: Int, dx: Float, dy: Float) {
        val s = session ?: return
        s.moveModelLight(index.toUInt(), dx, dy)
        modelLights = s.modelLights()
    }

    /** A drag across the studio: its camera goes round the model and up or down. */
    fun studioTurn(dx: Float, dy: Float) {
        session?.studioTurn(dx, dy)
    }

    fun studioZoom(scale: Float) {
        session?.studioZoom(scale)
    }

    /** Lights the model by the environment [name] (an asset in environments/), read off the main thread. */
    fun chooseEnvironment(name: String) {
        val s = session ?: return
        modelEnvironment = name
        viewModelScope.launch {
            val assets = getApplication<Application>().assets
            val hdr = withContext(Dispatchers.IO) { runCatching { assets.open("environments/$name.hdr").use { it.readBytes() } }.getOrNull() }
            if (hdr != null && session === s && modelEnvironment == name) s.setModelEnvironment(name, hdr)
        }
    }

    fun changeExposure(exposure: Float) {
        val s = session ?: return
        s.setModelExposure(exposure)
        modelExposure = s.modelExposure()
    }

    fun changeEnvironmentShown(shown: Boolean) {
        val s = session ?: return
        s.setModelEnvironmentShown(shown)
        modelEnvironmentShown = s.modelEnvironmentShown()
    }

    /** One finger across the studio's view: the model turns. */
    fun turnModel(dx: Float, dy: Float) {
        session?.turnModel(dx, dy)
    }

    /** Strokes on the model reach every surface under them, not only the nearest. */
    var paintThrough by mutableStateOf(false)
        private set

    fun changePaintThrough(on: Boolean) {
        val s = session ?: return
        s.setPaintThrough(on)
        paintThrough = s.paintThrough()
    }

    /** The model's meshes, each in its texture set; which one is open in the layers panel; which are hidden; their pictures. */
    var submeshes by mutableStateOf<List<io.github.artcraftandroid.procraft.core.SubmeshInfo>>(emptyList())
        private set
    var openSubmesh by mutableStateOf<Int?>(null)
        private set
    var submeshesHidden by mutableStateOf<List<Boolean>>(emptyList())
    var submeshesLocked by mutableStateOf<List<Boolean>>(emptyList())
    /** The meshes picked, which alone take strokes (none: the whole texture set). */
    var activeSubmeshes by mutableStateOf<List<Int>>(emptyList())
        private set
    val submeshThumbnails = androidx.compose.runtime.mutableStateMapOf<Int, ImageBitmap>()

    /** Opens submesh [index] in the layers panel (its texture set's layers under it), or closes it again. */
    fun openSubmesh(index: Int) {
        if (openSubmesh == index) {
            openSubmesh = null
            return
        }
        val m = submeshes.getOrNull(index) ?: return
        openSubmesh = index
        chooseTextureSet(m.textureSet.toInt())
        session?.pickSubmesh(index.toUInt())
        readMeshes()
    }

    /** Hides submesh [index] (or shows it again), saying which. */
    fun toggleSubmeshHidden(index: Int) {
        val s = session ?: return
        val hide = submeshesHidden.getOrNull(index) != true
        s.setSubmeshHidden(index.toUInt(), hide)
        readMeshes()
        showDone(if (hide) "Hide Submesh" else "Show Submesh")
    }

    /** Locks submesh [index] (or unlocks it), saying which. */
    fun toggleSubmeshLocked(index: Int) {
        val s = session ?: return
        val lock = submeshesLocked.getOrNull(index) != true
        s.setSubmeshLocked(index.toUInt(), lock)
        readMeshes()
        showDone(if (lock) "Lock mesh" else "Unlock mesh")
    }

    /** Adds submesh [index] to those picked, or takes it away; meshes picked share a texture set. */
    fun pickMoreSubmeshes(index: Int) {
        val s = session ?: return
        if (s.pickMoreSubmeshes(index.toUInt())) readMeshes()
        else showNotice("Those meshes aren't in the same texture set", warning = true)
    }

    /** What is hidden, locked and picked, as the core has it (after undo and redo too). */
    private fun readMeshes() {
        val s = session ?: return
        submeshesHidden = s.submeshesHidden()
        submeshesLocked = s.submeshesLocked()
        activeSubmeshes = s.activeSubmeshes().map { it.toInt() }
    }

    /** The name a dialog about the meshes strokes are meant for gives them. */
    fun meantMeshName(): String = session?.meantMeshName().orEmpty()

    /** Whether a selection drawn on a model reaches every surface under it, kept between artworks. */
    var selectionXRay by mutableStateOf(false)
        private set

    fun toggleSelectionXRay() {
        selectionXRay = !selectionXRay
        session?.setSelectionXRay(selectionXRay)
        interfacePrefs.edit().putBoolean(SELECTION_X_RAY, selectionXRay).apply()
    }

    /** A layer the meshes of a texture set share, asked about before it goes. */
    var deletingShared by mutableStateOf<LayerInfo?>(null)

    /** Deletes [l], asking first when several meshes share it. */
    fun deleteAsking(l: LayerInfo) {
        val shared = modelOpen && submeshes.count { it.textureSet.toInt() == textureSet } > 1
        if (shared) deletingShared = l else delete(l)
    }

    /** What a model newly opened warns of, while its dialog shows. */
    var modelWarnings by mutableStateOf<List<String>>(emptyList())

    /** Draws each submesh's picture again, as the model is seen now. */
    fun refreshSubmeshThumbnails() {
        val s = session ?: return
        for (i in submeshes.indices) {
            viewModelScope.launch {
                val image = withContext(Dispatchers.Default) {
                    val t = s.submeshThumbnail(i.toUInt(), THUMB_SIDE.toUInt()) ?: return@withContext null
                    val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                    bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                    bitmap.asImageBitmap()
                }
                if (image != null && session === s) submeshThumbnails[i] = image
            }
        }
    }

    /** The channel painted on the model's texture set: 0 its colour, 1 roughness, 2 metalness. */
    var modelChannel by mutableStateOf(0)
        private set

    /** Each channel's own colour (hue, saturation, brightness), kept while another is painted. */
    private val channelColors = arrayOfNulls<FloatArray>(3)

    /** A channel's tile was chosen (blue, the layer's row not): painting goes to that channel of the current layer. */
    var channelTileChosen by mutableStateOf(false)
        private set

    /** Chooses a layer's channel tile: [channel] painted from now on (an undo step). */
    fun chooseChannelTile(channel: Int) {
        val s = session ?: return
        if (channel !in 0..2) return
        s.chooseChannelTile(channel.toUInt())
        followModelChannel()
    }

    /** Layer [l]'s content in [channel] replaced by the picture at [uri], stretched over the texture. */
    fun replaceMaterialMap(l: LayerInfo, channel: Int, uri: android.net.Uri) {
        val s = session ?: return
        viewModelScope.launch {
            val image = withContext(Dispatchers.IO) { decodePicture(uri, io.github.artcraftandroid.procraft.ui.CanvasSpace.p3) }
            if (image == null) {
                message = "This picture can't be opened."
                return@launch
            }
            if (s.replaceMaterialMap(l.id, channel.toUInt(), image)) showDone("Replace Material Map Content")
            followModelChannel()
            loadThumbnail(l.id)
            refreshChannelThumbnails(l.id)
            refreshSubmeshThumbnails()
            refresh()
        }
    }

    /** A layer's row tapped on a model: the layer itself (its colour) is painted, no tile chosen (an undo step). */
    fun leaveChannelTiles() {
        val s = session ?: return
        s.leaveChannelTiles()
        followModelChannel()
    }

    /** The layer whose channels show under it in the layers panel, if one's do; and their pictures. */
    var channelTrayFor by mutableStateOf<ULong?>(null)
    val channelThumbnails = androidx.compose.runtime.mutableStateMapOf<Pair<Int, ULong>, ImageBitmap>()

    /**
     * Paints on [channel] of the texture set from now on (its layers stay the layers), with that
     * channel's own colour: roughness and metalness start black.
     */
    fun chooseChannel(channel: Int) {
        val s = session ?: return
        if (channel == modelChannel || channel !in 0..2) return
        s.setModelChannel(channel.toUInt())
        followModelChannel()
    }

    /** The channel and tile as the core has them now (a tile chosen, or its choice undone or redone), the channel's own colour shown. */
    private fun followModelChannel() {
        val s = session ?: return
        channelTileChosen = s.channelTileChosen()
        val now = s.modelChannel().toInt()
        if (now == modelChannel) return
        channelColors[modelChannel] = floatArrayOf(hue, saturation, brightness)
        modelChannel = now
        val c = channelColors[now] ?: if (now == 0) null else floatArrayOf(0f, 0f, 0f)
        c?.let { setColor(it[0], it[1], it[2]) }
        refresh()
        refreshThumbnails()
    }

    /** Shows layer [id]'s channels under it (or hides them), drawn afresh. */
    fun toggleChannelTray(id: ULong) {
        channelTrayFor = if (channelTrayFor == id) null else id
        if (channelTrayFor == id) refreshChannelThumbnails(id)
    }

    /** What undo or redo changed on a model, in the pictures the open Layers panel shows of it. */
    private fun refreshModelThumbnails() {
        if (!modelOpen || !layersShown) return
        channelTrayFor?.let { refreshChannelThumbnails(it) }
        refreshSubmeshThumbnails()
    }

    private fun refreshChannelThumbnails(id: ULong) {
        val s = session ?: return
        for (c in 0..2) {
            viewModelScope.launch {
                val image = withContext(Dispatchers.Default) {
                    val t = s.channelLayerThumbnail(c.toUInt(), id, THUMB_SIDE.toUInt()) ?: return@withContext null
                    val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                    bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                    bitmap.asImageBitmap()
                }
                if (image != null && session === s) channelThumbnails[c to id] = image
            }
        }
    }

    /** Paints on texture set [index] from now on: the layers become its layers. */
    fun chooseTextureSet(index: Int) {
        val s = session ?: return
        if (index == textureSet || index !in textureSets.indices) return
        // a texture set is opened on its colour, no tile chosen
        chooseChannel(0)
        channelTrayFor = null
        s.chooseTextureSet(index.toUInt())
        channelTileChosen = s.channelTileChosen()
        textureSet = index
        refresh()
        refreshThumbnails()
    }

    /**
     * A new artwork painting on the model in the file [uri] (named [name]: OBJ, USDZ or USDC, or
     * a zip holding one with its files), with the files picked along with it ([picked], by name:
     * an OBJ's material file and images). [bytes] are the file's, if already read; the artwork
     * is named [title], else after the file.
     */
    private suspend fun newFromModel(
        uri: android.net.Uri,
        name: String,
        picked: List<Pair<android.net.Uri, String>> = emptyList(),
        bytes: ByteArray? = null,
        title: String? = null,
    ) {
        val resolver = getApplication<Application>().contentResolver
        var why: String? = null
        val s = withContext(Dispatchers.IO) {
            runCatching {
                val file = bytes ?: resolver.openInputStream(uri)?.use { it.readBytes() } ?: return@runCatching null
                val files = picked.mapNotNull { (u, n) ->
                    runCatching { resolver.openInputStream(u)?.use { ModelFile(n, it.readBytes()) } }.getOrNull()
                }
                val artwork = (title ?: name.substringBeforeLast('.')).ifBlank { "Untitled Artwork" }
                CanvasSession.openModel(file, name, files, artwork, 0u)
                    .also(::loadModelTextures).also(::loadBrushes)
            }.onFailure {
                AppLog.e("ProCraft", "opening a model", it)
                why = (it as? io.github.artcraftandroid.procraft.core.MobileException.File)?.reason?.substringAfter(": ", "")
            }.getOrNull()
        }
        if (s == null) {
            message = why?.takeIf { it.isNotEmpty() }?.let { "This model can't be opened: $it." } ?: "This model can't be opened."
            return
        }
        start(s, store.newFolder(galleryDir), brushesLoaded = true)
        startedNew()
    }

    /**
     * The images a model's file brings (a USDZ's), decoded and scaled to its texture sets' side
     * into their Base Layers by the core: colour as it is, roughness and metalness from the
     * component they name, as grey. An image that can't be read is left out.
     */
    private fun loadModelTextures(s: CanvasSession) {
        s.loadModelTextures()
    }

    /**
     * A file from elsewhere into the gallery, with the import card: an artwork file (opened once
     * in, as the gallery's Import does), or a picture as a new artwork.
     */
    fun importFile(uri: android.net.Uri) {
        viewModelScope.launch { importWithCard(uri, open = true) }
    }

    /**
     * [uri] brought in with the import card showing its name; the one artwork it made opened if
     * [open]. Cancel throws away what it made.
     */
    private suspend fun importWithCard(uri: android.net.Uri, open: Boolean) {
        if (importBusy || exportShown != null) return
        val name = withContext(Dispatchers.IO) { fileName(uri) } ?: "Untitled"
        val made = withImportCard(name) { importOne(uri) } ?: return
        if (open && session == null && made.size == 1) openImported(made.first())
    }

    /**
     * An import under way as its card shows it: the file's [name], how far it has come (0..1), and
     * once [done]; [title] what it is doing ("Importing brushes" while a plugin's brush engine reads
     * the file, the name then with the file's size).
     */
    data class ImportShown(val name: String, val progress: Float, val done: Boolean = false, val title: String = "Importing")

    /** The import card, while a file is brought in (null without one). */
    var importShown by mutableStateOf<ImportShown?>(null)
        private set

    @Volatile
    private var importCancelled = false

    /** An import is under way (its card may have gone with Cancel while what it made is thrown away). */
    private var importBusy = false

    /** The gallery folders the import under way has made. */
    private val importMade = java.util.Collections.synchronizedList(mutableListOf<File>())

    /** A new gallery folder for an artwork being imported, kept as the import's. */
    private fun importFolder(): File = store.newFolder(galleryDir).also { importMade += it }

    /** How far the import has come as its work tells it (the copy in), 0..1. */
    @Volatile
    private var importStep = 0f

    /**
     * A brush file's reading while a plugin's brush engine makes its brushes: the card follows it
     * (set and cleared on the main thread, as the card's following reads it).
     */
    private var importReading: io.github.artcraftandroid.procraft.core.BrushFileReading? = null

    /** The import card's Cancel: the card goes at once, and what the import makes is thrown away. */
    fun cancelImport() {
        importCancelled = true
        importShown = null
    }

    /**
     * Runs [work], bringing in the file [name], with the import card: its pie follows the copy in,
     * creeps on while the file is read, and is full with a check once done (none if the work told
     * why it couldn't: its message says so). The artwork folders it made in the gallery, or null
     * if Cancel was tapped (they are thrown away; a picture or model opened as a new canvas
     * meanwhile stays).
     */
    private suspend fun withImportCard(name: String, work: suspend () -> Unit): List<File>? {
        importCancelled = false
        importBusy = true
        importMade.clear()
        importStep = 0f
        importShown = ImportShown(name, 0f)
        // counted, not compared: the canvas shows a message and clears it at once, which can come
        // before the work's end is looked at here
        val told = messagesGiven
        val following = viewModelScope.launch {
            var creep = 0f
            while (true) {
                creep += (IMPORT_CREEP_TO - creep) * IMPORT_CREEP
                if (importCancelled) importReading?.cancel()
                val size = importReading?.engineSize() ?: 0uL
                if (!importCancelled) {
                    importShown = if (size == 0uL) {
                        ImportShown(name, maxOf(importStep, creep))
                    } else {
                        // a plugin's brush engine reading the file: how much of it it has read
                        val progress = importReading?.engineProgress() ?: 0f
                        ImportShown("$name · ${fileSize(size.toLong())}", progress, title = "Importing brushes")
                    }
                }
                kotlinx.coroutines.delay(EXPORT_POLL_MS)
            }
        }
        try {
            work()
            following.cancel()
            val made = withContext(Dispatchers.IO) { importMade.toList().filter { it.isDirectory } }
            if (importCancelled) {
                withContext(Dispatchers.IO) { made.forEach { it.deleteRecursively() } }
                refreshGallery()
                return null
            }
            // full, then the check drawn in it before the card goes
            if (messagesGiven == told) {
                importShown = ImportShown(name, 1f, done = true)
                kotlinx.coroutines.delay(EXPORT_DONE_MS)
            }
            return made
        } finally {
            following.cancel()
            importShown = null
            importBusy = false
        }
    }

    /** The artwork just imported into [dir] opened, the gallery zooming into its cell. */
    private suspend fun openImported(dir: File) {
        val entries = withContext(Dispatchers.IO) { store.list(galleryDir) }
        galleryEntries = entries
        artworks = entries.filterIsInstance<Artwork>()
        artworks.firstOrNull { it.dir.name == dir.name }?.let { openArtwork(it) }
    }

    /**
     * Files from elsewhere into the gallery, one after another as [importFile] takes each; a
     * model among them takes the rest as the files picked with it (an OBJ's material file and
     * the images it maps).
     */
    fun importFiles(uris: List<android.net.Uri>) {
        viewModelScope.launch {
            val names = withContext(Dispatchers.IO) { uris.map(::fileName) }
            val models = uris.indices.filter { i -> names[i]?.let(::isModelName) == true }
            // each one opened is kept (closed, so saved) as the next comes in
            // the artwork open is left (saved) first, and the files come in after; one that can't be
            // saved stays, and they come in only if it is left without saving
            if (session != null) return@launch closeArtwork { importFiles(uris) }
            if (models.isEmpty()) {
                for (uri in uris) {
                    if (session != null) return@launch closeArtwork { importFiles(uris.drop(uris.indexOf(uri))) }
                    importWithCard(uri, open = uris.size == 1)
                }
                return@launch
            }
            val picked = (uris.indices - models.toSet()).mapNotNull { i -> names[i]?.let { uris[i] to it } }
            for (i in models) {
                if (session != null) return@launch closeArtwork { importFiles(uris) }
                newFromModel(uris[i], names[i] ?: continue, picked)
            }
        }
    }

    private fun isModelName(name: String) = MODEL_EXTENSIONS.any { name.endsWith(".$it", ignoreCase = true) }

    private suspend fun importOne(uri: android.net.Uri) {
        val resolver = getApplication<Application>().contentResolver
        val head = withContext(Dispatchers.IO) { runCatching { resolver.openInputStream(uri)?.use { s -> ByteArray(4).also { s.read(it) } } }.getOrNull() }
        val name = withContext(Dispatchers.IO) { fileName(uri) }
        // a file that can't be read at all (one the app isn't allowed to) is no picture either
        if (head == null) {
            message = "This file can't be opened."
            return
        }
        // another program's palette
        val foreign = head != null && String(head, Charsets.US_ASCII) == "ASEF" || name?.endsWith(".aco", ignoreCase = true) == true
        val zip = head != null && head[0] == 'P'.code.toByte() && head[1] == 'K'.code.toByte()
        // a zip is copied once and told by the names it holds, read from its end: a big artwork
        // isn't read into memory to find out what it is
        val zipFile = if (zip) withContext(Dispatchers.IO) { cacheCopy(uri) } else null
        if (zip && zipFile == null) {
            if (!importCancelled) message = if (copyNoRoom) NO_ROOM_TO_IMPORT else "This file can't be opened."
            return
        }
        try {
            importOne(uri, head, name, foreign, zipFile)
        } finally {
            zipFile?.delete()
        }
    }

    /** [importOne] past the file's first bytes: [zipFile], a copy of a zip, read as what it holds. */
    private suspend fun importOne(uri: android.net.Uri, head: ByteArray?, name: String?, foreign: Boolean, zipFile: File?) {
        val kind = zipFile?.let { f -> withContext(Dispatchers.IO) { io.github.artcraftandroid.procraft.core.zipFileKind(f.path) } }
        // the zip whole, read only for what needs all of it (a model's files)
        suspend fun zipBytes() = zipFile?.let { f -> withContext(Dispatchers.IO) { runCatching { f.readBytes() }.getOrNull() } }
        if (kind == io.github.artcraftandroid.procraft.core.ZipKind.Brushes && zipFile != null) {
            addBrushesFile(zipFile, name)
        } else if ((foreign || kind == io.github.artcraftandroid.procraft.core.ZipKind.Swatches) && importSwatches(uri)) {
            message = "Palette added."
        } else if (foreign) {
            message = "This palette can't be read."
        } else if (name != null && isModelName(name)) {
            newFromModel(uri, name)
        } else if (kind == io.github.artcraftandroid.procraft.core.ZipKind.ModelArtwork && zipFile != null) {
            // a model's artwork, whole
            val ok = withContext(Dispatchers.IO) {
                val dir = importFolder()
                io.github.artcraftandroid.procraft.core.unpackModelArtwork(zipFile.path, dir.path).also { if (!it) dir.deleteRecursively() }
            }
            if (ok) refreshGallery() else message = "This file can't be opened."
        } else if (kind is io.github.artcraftandroid.procraft.core.ZipKind.Model) {
            // a model zipped with its material file and images (as a folder of them)
            val title = kind.name.substringAfterLast('/').substringBeforeLast('.')
            newFromModel(uri, if (name?.endsWith(".zip", ignoreCase = true) == true) name else "${name ?: "model"}.zip", bytes = zipBytes(), title = title)
        } else if (name != null && isOtherBrushFile(name)) {
            // another app's brushes, read from a copy (a zip's is made already)
            val copy = zipFile ?: withContext(Dispatchers.IO) { cacheCopy(uri) }
            if (copy == null) {
                if (!importCancelled) message = if (copyNoRoom) NO_ROOM_TO_IMPORT else "This file has no brushes in it."
            } else {
                try {
                    addBrushesFile(copy, name)
                } finally {
                    if (copy !== zipFile) withContext(Dispatchers.IO) { copy.delete() }
                }
            }
        } else if (head != null && String(head, Charsets.ISO_8859_1) == "8BPS") {
            importPsd(uri, name)
        } else if (head != null && String(head, Charsets.ISO_8859_1) == "%PDF") {
            importPdf(uri, name)
        } else if (zipFile != null) {
            // an artwork file of ours, or a layered package
            val fullBefore = io.github.artcraftandroid.procraft.core.storageFullWrites()
            var failure: Throwable? = null
            val ok = withContext(Dispatchers.IO) {
                val dir = importFolder()
                val read = runCatching { zipFile.inputStream().use { io.github.artcraftandroid.procraft.gallery.ArtworkFile.read(it, dir) } }
                failure = read.exceptionOrNull()
                (read.getOrNull() == true || importPackage(zipFile, dir)).also { if (!it) dir.deleteRecursively() }
            }
            if (ok) refreshGallery() else message = if (noRoom(fullBefore, failure)) NO_ROOM_TO_IMPORT else "This file can't be opened."
        } else {
            // named after its file, as a picture opened on the computer is
            pictureArtwork(uri, name?.substringBeforeLast('.')?.trim()?.ifBlank { null } ?: "Untitled Artwork")
        }
    }

    /**
     * A PDF from [uri] made into a new artwork named after its file: each page a layer ("Page 1"
     * at the bottom), drawn on white at [PDF_DPI] (the long side kept within [PDF_MOST_SIDE]) and
     * fitted to the first page's size, with Page Assist on; a message says why if it can't be.
     */
    private suspend fun importPdf(uri: android.net.Uri, name: String?) {
        val app = getApplication<Application>()
        val fullBefore = io.github.artcraftandroid.procraft.core.storageFullWrites()
        var failure: Throwable? = null
        val outcome = withContext(Dispatchers.IO) {
            val pages = File(app.cacheDir, "pdf-${System.nanoTime()}").apply { mkdirs() }
            val dir = importFolder()
            try {
                app.contentResolver.openFileDescriptor(uri, "r")?.use { fd ->
                    android.graphics.pdf.PdfRenderer(fd).use { pdf ->
                        if (pdf.pageCount == 0) return@use io.github.artcraftandroid.procraft.core.PagesOutcome.Unreadable
                        // the canvas: the first page's size at the resolution, within the most side
                        val (w, h) = pdf.openPage(0).use { p ->
                            val scale = minOf(PDF_DPI / 72f, PDF_MOST_SIDE / maxOf(p.width, p.height).toFloat())
                            (p.width * scale).roundToInt().coerceAtLeast(1) to (p.height * scale).roundToInt().coerceAtLeast(1)
                        }
                        // more pages than a canvas this size holds as layers: none drawn, as none will be taken
                        val most = io.github.artcraftandroid.procraft.core.layersFor(w.toUInt(), h.toUInt())
                        if (pdf.pageCount.toUInt() > most) return@use io.github.artcraftandroid.procraft.core.PagesOutcome.TooManyPages(most)
                        val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                        for (i in 0 until pdf.pageCount) {
                            pdf.openPage(i).use { p ->
                                bitmap.eraseColor(android.graphics.Color.WHITE)
                                // each page fitted into the canvas, in its middle
                                val s = minOf(w / p.width.toFloat(), h / p.height.toFloat())
                                val m = android.graphics.Matrix().apply {
                                    postScale(s, s)
                                    postTranslate((w - p.width * s) / 2f, (h - p.height * s) / 2f)
                                }
                                p.render(bitmap, null, m, android.graphics.pdf.PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                            }
                            File(pages, "page-${i + 1}.png").outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
                        }
                        bitmap.recycle()
                        io.github.artcraftandroid.procraft.core.importPages(
                            pages.path, pdf.pageCount.toUInt(), w.toUInt(), h.toUInt(), PDF_DPI, dir.path,
                            name?.substringBeforeLast('.')?.trim().orEmpty(),
                        )
                    }
                } ?: io.github.artcraftandroid.procraft.core.PagesOutcome.Unreadable
            } catch (e: Exception) {
                AppLog.e("ProCraft", "importing a PDF", e)
                failure = e
                io.github.artcraftandroid.procraft.core.PagesOutcome.Unreadable
            } finally {
                pages.deleteRecursively()
            }.also { if (it != io.github.artcraftandroid.procraft.core.PagesOutcome.Imported) dir.deleteRecursively() }
        }
        when (outcome) {
            io.github.artcraftandroid.procraft.core.PagesOutcome.Imported -> refreshGallery()
            is io.github.artcraftandroid.procraft.core.PagesOutcome.TooManyPages ->
                message = "This PDF has more pages than a canvas its size can hold as layers (${outcome.most})."
            io.github.artcraftandroid.procraft.core.PagesOutcome.Unreadable ->
                message = if (noRoom(fullBefore, failure)) NO_ROOM_TO_IMPORT else "This PDF can't be opened."
        }
    }

    /** A layered PSD from [uri] made into a new artwork, named after its file; a message says why if it can't be. */
    private suspend fun importPsd(uri: android.net.Uri, name: String?) {
        val app = getApplication<Application>()
        val fullBefore = io.github.artcraftandroid.procraft.core.storageFullWrites()
        var failure: Throwable? = null
        val outcome = withContext(Dispatchers.IO) {
            val temp = File(app.cacheDir, "import-${System.nanoTime()}.psd")
            val dir = importFolder()
            try {
                app.contentResolver.openInputStream(uri)?.use { input -> temp.outputStream().use { input.copyTo(it) } }
                io.github.artcraftandroid.procraft.core.importPsd(temp.path, dir.path, name?.substringBeforeLast('.')?.trim().orEmpty())
            } catch (e: Exception) {
                AppLog.e("ProCraft", "importing a PSD", e)
                failure = e
                io.github.artcraftandroid.procraft.core.PsdOutcome.Unreadable
            } finally {
                temp.delete()
            }.also { if (it != io.github.artcraftandroid.procraft.core.PsdOutcome.Imported) dir.deleteRecursively() }
        }
        when (outcome) {
            io.github.artcraftandroid.procraft.core.PsdOutcome.Imported -> refreshGallery()
            is io.github.artcraftandroid.procraft.core.PsdOutcome.TooManyLayers ->
                message = "This file has more layers than a canvas its size can hold (${outcome.most})."
            io.github.artcraftandroid.procraft.core.PsdOutcome.TooLarge -> message = "This file's canvas is larger than this device can hold."
            io.github.artcraftandroid.procraft.core.PsdOutcome.Unsupported -> message = "This kind of PSD can't be opened."
            io.github.artcraftandroid.procraft.core.PsdOutcome.Unreadable ->
                message = if (noRoom(fullBefore, failure)) NO_ROOM_TO_IMPORT else "This file can't be opened."
        }
    }

    /** The last [cacheCopy] failed for want of room on the device. */
    @Volatile
    private var copyNoRoom = false

    /**
     * Whether an import that failed did for want of room: a write of the core's found the storage
     * full since it counted [fullBefore], or what failed ([failure]) says so.
     */
    private fun noRoom(fullBefore: ULong, failure: Throwable?): Boolean =
        io.github.artcraftandroid.procraft.core.storageFullWrites() != fullBefore ||
            failure?.message?.let { io.github.artcraftandroid.procraft.core.storageWasFull(it) } == true

    /**
     * The file at [uri] copied whole into the cache (streamed through, never held in memory), or
     * none (with [copyNoRoom] set when there wasn't room for it); the import card's pie follows it,
     * and its Cancel stops it.
     */
    private fun cacheCopy(uri: android.net.Uri): File? {
        val temp = File(getApplication<Application>().cacheDir, "import-${System.nanoTime()}.zip")
        val resolver = getApplication<Application>().contentResolver
        val size = runCatching { resolver.openFileDescriptor(uri, "r")?.use { it.statSize } }.getOrNull() ?: -1L
        copyNoRoom = false
        // a file the device has no room for isn't begun
        if (size > 0 && temp.parentFile?.usableSpace?.let { it < size + COPY_ROOM_SPARE } == true) {
            copyNoRoom = true
            return null
        }
        return runCatching {
            resolver.openInputStream(uri)?.use { input ->
                temp.outputStream().use { out ->
                    val buffer = ByteArray(1 shl 16)
                    var copied = 0L
                    while (true) {
                        if (importCancelled) error("cancelled")
                        val n = input.read(buffer)
                        if (n < 0) break
                        out.write(buffer, 0, n)
                        copied += n
                        if (size > 0) importStep = IMPORT_COPY_SHARE * copied / size
                    }
                }
            } ?: error("nothing to read")
            temp
        }.getOrElse {
            // (the device filling up meanwhile, whatever else wrote to it)
            copyNoRoom = it is java.io.IOException && it.message.orEmpty().contains("ENOSPC")
            if (!importCancelled) AppLog.e("ProCraft", "copying a file in", it)
            temp.delete()
            null
        }
    }

    /**
     * The layered package in [source] (a copy in the cache) made into the artwork folder [dir]: its
     * layers, settings and preview (as the gallery's thumbnail until it is opened); false if it isn't one.
     */
    private fun importPackage(source: File, dir: File): Boolean {
        return try {
            val s = runCatching { CanvasSession.openPackage(source.path) }.getOrNull() ?: return false
            s.save(dir.path)
            // its time-lapse: the settings, and its videos as they are
            val segments = File(getApplication<Application>().cacheDir, "segments-${System.nanoTime()}")
            try {
                runCatching { io.github.artcraftandroid.procraft.core.packageTimeLapse(source.path, segments.path) }
                    .getOrNull()?.let { TimeLapse(dir).take(it) }
            } finally {
                segments.deleteRecursively()
            }
            java.util.zip.ZipFile(source).use { zip ->
                zip.getEntry("QuickLook/Thumbnail.png")?.let { e ->
                    zip.getInputStream(e).use { input -> File(dir, "thumbnail.png").outputStream().use { input.copyTo(it) } }
                }
            }
            true
        } catch (e: Exception) {
            AppLog.e("ProCraft", "importing a package", e)
            false
        }
    }

    /**
     * The open artwork as a layered package in the cache, to share, named with [extension] (ours or
     * the other app's). Its time-lapse's frames not yet in videos are made into them first, which
     * can take minutes for a long one: the card's pie fills half with that (else none of it), and
     * Cancel stops it as it does the package.
     */
    suspend fun exportPackageFile(extension: String = OWN_EXTENSION): File? {
        val s = session ?: return null
        val t = timeLapse
        val videos = VideosMade()
        return withExportCard(
            "The artwork couldn't be exported.",
            what = "package",
            progress = { videos.share(s.exportProgress()) },
            stage = { videos.stage ?: s.exportStage() },
        ) {
            withContext(Dispatchers.IO) {
                val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), true)
                val out = File(File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }, "$base.$extension")
                val lapse = t?.let { lapse -> videos.made(lapse) { !exportCancelled } ?: return@withContext null }
                runCatching {
                    s.exportPackage(out.path, System.nanoTime().toULong(), lapse)
                    out
                }.onFailure { if (!exportCancelled) AppLog.e("ProCraft", "exporting a package", it) }.getOrNull()
            }
        }
    }

    /**
     * The gallery zooming into an artwork as it opens ([opening]), or out of it as it closes: the
     * artwork's cell and where its canvas is (window pixels), and closing, a picture of the canvas;
     * the cell shows the artwork turned by [turns] quarter turns clockwise.
     */
    class GalleryZoom(
        val cell: androidx.compose.ui.geometry.Rect,
        val canvas: CanvasPlace,
        val opening: Boolean,
        val picture: androidx.compose.ui.graphics.ImageBitmap? = null,
        val turns: Int = 0,
    )

    /**
     * Where a canvas is on screen: its middle, its size as it is drawn (not turned; window pixels),
     * how far its view turns it (radians, clockwise on screen) and whether it shows mirrored.
     */
    class CanvasPlace(
        val centre: Offset,
        val size: androidx.compose.ui.geometry.Size,
        val angle: Float,
        val mirrored: Boolean,
    )

    var galleryZoom by mutableStateOf<GalleryZoom?>(null)

    /** Where each artwork's thumbnail was last shown in the gallery (window pixels), by its folder's name. */
    val thumbAt = mutableMapOf<String, androidx.compose.ui.geometry.Rect>()

    /** The box each artwork's thumbnail was last shown fitted in (window pixels), by its folder's name. */
    val thumbBoxAt = mutableMapOf<String, androidx.compose.ui.geometry.Rect>()

    /** The gallery's grid, kept so it is where it was when the gallery comes back. */
    val galleryGrid = androidx.compose.foundation.lazy.grid.LazyGridState()

    /** The window's size in pixels, as the gallery last saw it. */
    var windowPx = androidx.compose.ui.unit.IntSize(1, 1)

    /** Where [s]'s canvas is on screen through the view [m] (as `viewMatrix` gives it), window pixels. */
    private fun canvasPlace(s: CanvasSession, m: List<Float>): CanvasPlace {
        val info = s.info()
        val (w, h) = info.width.toFloat() to info.height.toFloat()
        val centre = Offset(m[0] * w / 2f + m[2] * h / 2f + m[4], m[1] * w / 2f + m[3] * h / 2f + m[5])
        // the canvas's down axis on screen gives its scale and turn whether or not it is mirrored
        // (a mirror turns its across axis round)
        val scale = kotlin.math.hypot(m[2], m[3])
        val angle = kotlin.math.atan2(-m[2], m[3])
        val mirrored = m[0] * m[3] - m[1] * m[2] < 0f
        return CanvasPlace(centre, androidx.compose.ui.geometry.Size(w * scale, h * scale), angle, mirrored)
    }

    /**
     * Waits (off the main thread, as a big artwork's first frame holds the session a while) until
     * the open artwork's canvas has drawn a frame, or a few seconds have passed by the clock; if the
     * canvas can't draw (the device's GPU couldn't make it), says so at once. A call into the
     * session that blocks (its first frame holding it) can't hold the wait, and with it the
     * opening zoom's cover, past that.
     */
    suspend fun awaitCanvasDrawn() {
        val s = session ?: return
        val failed = askUntil(viewModelScope, CANVAS_DRAWN_LIMIT_MS, CANVAS_POLL_MS) {
            val info = runCatching { s.info() }.getOrNull()
            when {
                info == null -> false
                info.error != null -> true
                info.frames != 0uL -> false
                else -> null
            }
        } ?: false
        if (failed && session === s) message = "This device's graphics can't draw the canvas."
    }

    /**
     * The home screen's Recent artwork widget was tapped: the artwork worked on last opens, once the window
     * has its size (the app may only now be starting); nothing if one is already open.
     */
    fun openMostRecent() {
        if (opening || session != null) return
        viewModelScope.launch {
            var waited = 0L
            while (windowPx.width <= 1 && waited < WINDOW_WAIT_MS) {
                kotlinx.coroutines.delay(CANVAS_POLL_MS)
                waited += CANVAS_POLL_MS
            }
            val a = withContext(Dispatchers.IO) { store.mostRecent() } ?: return@launch
            openArtwork(a)
        }
    }

    /**
     * Opens artwork [a], the gallery zooming into its cell; then [then]. One whose opening ended the
     * app last time (stopped for memory, or crashed) is asked about first ([openingEndedApp]) unless
     * opened [anyway], so it can't take the app down each time it is picked.
     */
    fun openArtwork(a: Artwork, anyway: Boolean = false, then: (() -> Unit)? = null) {
        // one artwork open at a time: a second session on it would leave the screen on the first
        if (opening || session != null) return
        opening = true
        val cell = thumbAt[a.dir.name]
        viewModelScope.launch {
            if (!anyway && withContext(Dispatchers.IO) { io.github.artcraftandroid.procraft.core.openingEndedApp(a.dir.path) }) {
                val end = withContext(Dispatchers.IO) { howOpeningEnded(a.dir) }
                opening = false
                openingEndedApp = OpeningEndedApp(a, then, end)
                return@launch
            }
            val s = withContext(Dispatchers.IO) {
                runCatching {
                    CanvasSession.open(a.dir.path).also {
                        loadBrushes(it)
                        // a plugin's own artwork goes to its plugin (on); else it shows what it last drew
                        if (it.pluginKind() != null) it.openPluginArtwork(plugins)
                    }
                }
            }
            opening = false
            s.onSuccess {
                val m = it.openingViewMatrix(windowPx.width.toUInt(), windowPx.height.toUInt())
                galleryZoom = cell?.let { c -> GalleryZoom(c, canvasPlace(it, m), opening = true, turns = a.turns) }
                start(it, a.dir, brushesLoaded = true)
                then?.invoke()
            }.onFailure { message = "This artwork can't be opened." }
        }
    }

    /**
     * How the run whose opening of the artwork in [dir] ended the app ended, as Android keeps how the
     * app's runs ended (Android 11 on): the system short of memory, a crash, or not known (the core
     * reads Android's reason).
     */
    private fun howOpeningEnded(dir: File): io.github.artcraftandroid.procraft.core.RunEnd {
        val unknown = io.github.artcraftandroid.procraft.core.RunEnd.UNKNOWN
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.R) return unknown
        val run = io.github.artcraftandroid.procraft.core.openingEndedRun(dir.path) ?: return unknown
        val app = getApplication<Application>()
        val ended = runCatching {
            app.getSystemService(android.app.ActivityManager::class.java)?.getHistoricalProcessExitReasons(app.packageName, run.toInt(), 1)?.firstOrNull()
        }.getOrNull() ?: return unknown
        return io.github.artcraftandroid.procraft.core.androidRunEnd(ended.reason)
    }

    /** How many of the gallery's artworks being shared are written. */
    @Volatile
    private var galleryShared = 0

    /** The gallery's artwork being written, opened just for it (its stage and progress are the export's). */
    @Volatile
    private var galleryOpen: CanvasSession? = null

    /** Its time-lapse's videos being made (a package's). */
    @Volatile
    private var galleryVideos = VideosMade()

    /** How far the gallery's share of [count] artworks has come (0..1), within the one being written too. */
    private fun galleryProgress(count: Int): Float {
        val within = galleryOpen?.let { s -> runCatching { s.exportProgress() }.getOrNull() }?.let(galleryVideos::share) ?: 0f
        return ((galleryShared + within) / count.coerceAtLeast(1)).coerceIn(0f, 1f)
    }

    /** Where the gallery's share is, for the log: which artwork, and its own stage. */
    private fun galleryStage(): String {
        val within = galleryVideos.stage ?: galleryOpen?.let { s -> runCatching { s.exportStage() }.getOrNull() }.orEmpty()
        return listOf(exportStage, within).filter { it.isNotEmpty() }.joinToString(": ")
    }

    /**
     * Artworks from the gallery written as [format] (as [shareableFiles]) with the export card, its
     * pie filling as each artwork is written; its Cancel stops the one being written. Null if
     * cancelled or none could be written (that is told); some left out are told too.
     */
    suspend fun shareFromGallery(list: List<Artwork>, format: String, pdfQuality: Int = 100, group: String = GROUP_NAME): Pair<List<File>, String>? {
        galleryShared = 0
        val missed = java.util.Collections.synchronizedList(mutableListOf<String>())
        val made = withCard(
            "The artwork couldn't be exported.",
            { galleryProgress(list.size) },
            what = "$format of ${list.size} from the gallery",
            stage = ::galleryStage,
            discard = { (files, _) -> files.forEach { it.delete() } },
        ) {
            shareableFiles(list, format, pdfQuality, group, missed) { written -> galleryShared = written }
                .takeIf { it.first.isNotEmpty() }
        }
        // some written, some not: those left out said, not shared as if all were
        if (made != null && missed.isNotEmpty()) showNotice(galleryMissedNote(missed.size, list.size), warning = true)
        return made
    }

    /**
     * Artworks from the gallery written as [format] (one of [SHARE_FORMATS] but the animated ones)
     * into the cache, to share; with the type they are. Several as a PDF are one file named
     * [group], a page each in their order. [written] hears how many are done after each; [missed]
     * hears the name of each that couldn't be written. A cancelled export stops the one being
     * written.
     */
    suspend fun shareableFiles(
        list: List<Artwork>,
        format: String,
        pdfQuality: Int = 100,
        group: String = GROUP_NAME,
        missed: MutableList<String>? = null,
        written: (Int) -> Unit = {},
    ): Pair<List<File>, String> = withContext(Dispatchers.IO) {
        val (extension, mime) = when (format) {
            "PSD" -> "psd" to "image/vnd.adobe.photoshop"
            "PDF" -> "pdf" to "application/pdf"
            "JPEG" -> "jpg" to "image/jpeg"
            "PNG" -> "png" to "image/png"
            "TIFF" -> "tif" to "image/tiff"
            PACKAGE_LABEL -> PACKAGE_EXTENSION to "application/octet-stream"
            else -> OWN_EXTENSION to "application/octet-stream"
        }
        val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
        if (format == "PDF" && list.size >= 2) return@withContext groupPdf(list, File(dir, "${io.github.artcraftandroid.procraft.core.exportFileName(group, false)}.$extension"), pdfQuality, missed, written) to mime
        val used = mutableSetOf<String>()
        val files = mutableListOf<File>()
        for ((i, a) in list.withIndex()) {
            if (exportCancelled) break
            exportStage = "artwork ${i + 1} of ${list.size}"
            val base = io.github.artcraftandroid.procraft.core.exportFileName(a.name, false)
            var name = base
            var n = 2
            while (!used.add(name)) name = "$base ${n++}"
            val file = File(dir, "$name.$extension")
            galleryVideos = VideosMade()
            val why = io.github.artcraftandroid.procraft.gallery.exportArtwork(
                a.dir, format, file, pdfQuality,
                opened = ::openedToExport,
                going = { !exportCancelled },
                videos = galleryVideos,
            )
            if (why == null) {
                files.add(file)
            } else if (!exportCancelled) {
                missed?.add(a.name)
                AppLog.w(TAG, "artwork ${i + 1} of ${list.size} wasn't exported as $format: $why")
            }
            written(i + 1)
        }
        files to mime
    }

    /**
     * An artwork just opened to be exported from the gallery ([s]; null once it is closed): the
     * card's Cancel reaches it, even one that came as it opened.
     */
    private fun openedToExport(s: CanvasSession?) {
        galleryOpen = s
        exportStops = if (s != null) ({ s.cancelExport() }) else null
        if (s != null && exportCancelled) s.cancelExport()
    }

    /**
     * Artworks [list] as one PDF at [out], a page each in their order (each its picture at its own
     * size, kept at [quality]); one that can't be read is left out. Nothing if cancelled or none
     * could be written. [written] hears how many are done after each.
     */
    private fun groupPdf(list: List<Artwork>, out: File, quality: Int, missed: MutableList<String>?, written: (Int) -> Unit): List<File> =
        runCatching {
            io.github.artcraftandroid.procraft.core.PdfBook.create(out.path, quality.coerceIn(1, 100).toUByte()).use { book ->
                for ((i, a) in list.withIndex()) {
                    // left unfinished, the book leaves nothing
                    if (exportCancelled) return@runCatching emptyList<File>()
                    exportStage = "page ${i + 1} of ${list.size}"
                    val added = runCatching {
                        CanvasSession.open(a.dir.path).use { s ->
                            s.resetExportProgress()
                            openedToExport(s)
                            try {
                                if (!s.prepareOffscreen()) error("its canvas couldn't be made (the lines above say why)")
                                book.add(s)
                            } finally {
                                openedToExport(null)
                            }
                        }
                    }
                    added.exceptionOrNull()?.takeIf { !exportCancelled }?.let {
                        missed?.add(a.name)
                        AppLog.e("ProCraft", "page ${i + 1} of ${list.size} of a PDF", it)
                    }
                    written(i + 1)
                }
                if (exportCancelled || book.pages() == 0u) return@runCatching emptyList<File>()
                book.finish()
                listOf(out)
            }
        }.onFailure { AppLog.e("ProCraft", "sharing a PDF", it) }.getOrDefault(emptyList())

    /**
     * Opens artwork [a] to set up its animated export as [kind], going back to the gallery after;
     * the export shows once the canvas is made, as its frames and file are read from it.
     */
    fun openForAnimatedExport(a: Artwork, kind: Animated) {
        openArtwork(a) {
            exportingFromGallery = true
            val s = session ?: return@openArtwork
            viewModelScope.launch {
                val started = android.os.SystemClock.uptimeMillis()
                while (session === s && !s.canvasMade()) {
                    // one never made (its device lost, or no memory for it) is told, and the
                    // gallery comes back, rather than the artwork shown with no export for good
                    val waited = android.os.SystemClock.uptimeMillis() - started
                    if (waited > CANVAS_WAIT_MS) {
                        AppLog.w(TAG, "the animated export ($kind) given up on: the artwork's canvas wasn't made in $waited ms")
                        showNotice("This artwork can't be exported.", warning = true)
                        endAnimatedExport()
                        return@launch
                    }
                    kotlinx.coroutines.delay(16)
                }
                if (session === s) {
                    AppLog.i(TAG, "the animated export ($kind) shows: the artwork's canvas made in ${android.os.SystemClock.uptimeMillis() - started} ms")
                    animatedExport = kind
                }
            }
        }
    }

    fun deleteArtwork(a: Artwork) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.delete(a) }
            refreshGallery()
        }
    }

    fun duplicateArtwork(a: Artwork) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.duplicate(a) }
            refreshGallery()
        }
    }

    /** Stack [s] deleted, with every artwork in it. */
    fun deleteStack(s: io.github.artcraftandroid.procraft.gallery.Stack) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.deleteStack(s) }
            refreshGallery()
        }
    }

    /** A copy of stack [s] right after it, each of its artworks copied. */
    fun duplicateStack(s: io.github.artcraftandroid.procraft.gallery.Stack) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.duplicateStack(s) }
            refreshGallery()
        }
    }

    /** [e] dragged to [to] in the gallery or stack showing (its place in the list without it), out of its stack if it was in one. */
    fun moveInGallery(e: io.github.artcraftandroid.procraft.gallery.GalleryEntry, to: Int) {
        // at once, so the cells move as the finger lifts
        val shown = galleryEntries.filter { it.dir != e.dir }.toMutableList()
        shown.add(to.coerceIn(0, shown.size), e)
        galleryEntries = shown
        artworks = shown.filterIsInstance<Artwork>()
        viewModelScope.launch {
            val into = galleryDir
            withContext(Dispatchers.IO) { store.move(e, to, into) }
            refreshGallery()
        }
    }

    /** [e] taken out of the stack open to the gallery's front (let go on the way back). */
    fun takeOutOfStack(e: io.github.artcraftandroid.procraft.gallery.GalleryEntry) {
        if (openStack == null) return
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.move(e, 0, store.root) }
            refreshGallery()
        }
    }

    /** Artwork [a] dropped onto [onto] in the gallery: with an artwork it makes a stack, [a] first; a stack takes it in first. */
    fun dropOnto(a: Artwork, onto: io.github.artcraftandroid.procraft.gallery.GalleryEntry) {
        if (openStack != null || a.dir == onto.dir) return
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.putOnto(a, onto) }
            refreshGallery()
        }
    }

    fun renameArtwork(a: Artwork, name: String) {
        if (name.isBlank()) return
        viewModelScope.launch {
            withContext(Dispatchers.IO) { store.rename(a, name) }
            refreshGallery()
        }
    }

    /** An artwork being left couldn't be saved: what is asked (stay, or leave without saving), and what was to follow leaving. */
    data class LeaveUnsaved(val title: String, val message: String, val then: (() -> Unit)?)

    /** Asked while the artwork open couldn't be saved to leave it (the storage full, say): it stays open meanwhile. */
    var leaveUnsaved by mutableStateOf<LeaveUnsaved?>(null)
        private set

    /** The open artwork is being saved to leave it. */
    private var leaving = false

    /**
     * Saves the open artwork and goes back to the gallery, then [then]. An artwork is never left with
     * work only in memory: one that can't be saved (the storage full, say) stays open, kept saved
     * again, and [leaveUnsaved] asks whether to stay or leave without saving (the core's rule, as
     * the desktop app's).
     */
    fun closeArtwork(then: (() -> Unit)? = null) {
        if (leaving) return
        endFilling()
        endLayerOpacity()
        endTransform(true)
        // Color Fill fills as the selection tool closes
        closeSelecting()
        endAdjustment(true)
        val s = session ?: return
        noteTime()
        keepChoices(s)
        val dir = artworkDir ?: return leave(s, null, saved = false, then)
        leaving = true
        closingSaves.incrementAndGet()
        viewModelScope.launch {
            val outcome = try {
                withContext(Dispatchers.IO) { s.saveToLeave(dir.path) }
            } finally {
                closingSaves.decrementAndGet()
                leaving = false
            }
            if (session !== s) return@launch
            when (outcome) {
                is io.github.artcraftandroid.procraft.core.Leaving.Left -> {
                    told(Result.success(true))
                    leave(s, dir, saved = true, then)
                }
                is io.github.artcraftandroid.procraft.core.Leaving.Stays -> {
                    // still open: its time counts again, and the person chooses
                    resumeTracking()
                    leaveUnsaved = LeaveUnsaved(outcome.title, outcome.message, then)
                }
                is io.github.artcraftandroid.procraft.core.Leaving.Lost -> {
                    // the graphics stopped: nothing more can be saved, nor would staying save it; left
                    // as last saved (its folder never written over), and said so once
                    leave(s, dir, saved = false, then)
                    message = outcome.message
                }
            }
        }
    }

    /** Stays on the artwork that couldn't be saved (the default). */
    fun stayUnsaved() {
        leaveUnsaved = null
    }

    /** Leaves the artwork that couldn't be saved without saving it: what wasn't saved is lost, its last save stays as it was. */
    fun leaveWithoutSaving() {
        val asked = leaveUnsaved ?: return
        leaveUnsaved = null
        val s = session ?: return
        noteTime()
        leave(s, artworkDir, saved = false, asked.then)
    }

    /**
     * Goes back to the gallery from [s], open on the artwork in [dir]: saved there ([saved]) or left
     * without saving, then [then]. Its memory is let go, and the frames it recorded made into one
     * more video (only once saved: the storage full, they stay pictures).
     */
    private fun leave(s: CanvasSession, dir: File?, saved: Boolean, then: (() -> Unit)?) {
        strokeSound.follow(null, false)
        s.detachProjection()
        // the gallery zooms out of the artwork's cell, the canvas fading away over it; the cell as
        // it will show, turned as the canvas is left
        val turns = s.shownTurns().toInt()
        val cell = dir?.let { d ->
            val info = s.info()
            val shown = Artwork(d, "", info.width.toInt(), info.height.toInt(), 0, turns)
            thumbBoxAt[d.name]?.let { io.github.artcraftandroid.procraft.ui.fittedIn(it, shown.ratio) } ?: thumbAt[d.name]
        }
        // the canvas as it is left: what the gallery zooms out of, and once saved the artwork's thumbnail until its file
        // is read (unturned: a thumbnail is turned as it shows)
        val meanwhile = saved && dir != null && turns == 0
        val picture = if (cell == null && !meanwhile) null else s.canvasThumbnail(CLOSING_PICTURE_SIDE.toUInt())?.let { t ->
            val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
            bitmap.asImageBitmap()
        }
        galleryZoom = cell?.let { c -> GalleryZoom(c, canvasPlace(s, s.viewMatrix()), opening = false, picture = picture, turns = turns) }
        if (meanwhile && picture != null) io.github.artcraftandroid.procraft.ui.showThumbnailMeanwhile(File(dir, "thumbnail.png").path, picture)
        // a plugin's panel goes with the artwork it was open over
        closePluginPanel()
        val lapse = timeLapse
        session = null
        wideColorWindow = false
        artworkDir = null
        panel = Panel.NONE
        screen = Screen.GALLERY
        forgetReference()
        closingSaves.incrementAndGet()
        viewModelScope.launch {
            try {
                backInGallery(
                    saved,
                    list = {
                        val entries = withContext(Dispatchers.IO) { store.list(openStack?.dir ?: store.root) }
                        if (screen == Screen.GALLERY) {
                            galleryEntries = entries
                            artworks = entries.filterIsInstance<Artwork>()
                        }
                    },
                    tidy = {
                        withContext(Dispatchers.IO) {
                            // (saved: its autosave ended already; left without saving: it ends now)
                            s.stopAutosave()
                            // its memory free at once, not when the object is collected
                            s.releaseCanvas()
                            // the frames it recorded made into one more video, their pictures then gone, as
                            // the artwork file keeps a time-lapse
                            lapse?.let {
                                if (saved) runCatching { it.forPackage() }
                                it.close()
                            }
                        }
                    },
                )
            } finally {
                closingSaves.decrementAndGet()
            }
            galleryVersion++
            refreshGallery()
            galleryOpened()
        }
        then?.invoke()
    }

    /** Artworks left that are still being saved. */
    private val closingSaves = java.util.concurrent.atomic.AtomicInteger(0)

    /** Gallery Recovery, once what is being saved is kept: artworks the gallery can't show stacked as Recovered Artworks. */
    suspend fun recoverLostArtworks() {
        while (closingSaves.get() > 0) kotlinx.coroutines.delay(100)
        withContext(Dispatchers.IO) { store.recoverLost() }
        galleryVersion++
        refreshGallery()
    }

    /** When time on the open artwork last started counting (elapsed realtime), 0 while away. */
    private var activeSince = 0L

    /** Adds the time since it last started counting to the artwork's, and stops counting. */
    private fun noteTime() {
        val s = session ?: return
        val now = android.os.SystemClock.elapsedRealtime()
        if (activeSince > 0) s.addTrackedTime((now - activeSince).coerceAtLeast(0).toULong())
        activeSince = 0
    }

    /** The app is back in front: time on the open artwork counts again. */
    fun resumeTracking() {
        if (session != null) activeSince = android.os.SystemClock.elapsedRealtime()
    }

    /** What each touch gesture does. */
    val gestures = GestureSettings(app.getSharedPreferences("gestures", android.content.Context.MODE_PRIVATE))

    /**
     * The pen's side button did what the shared touches set it to: the tool, the eyedropper and
     * drawing assist read again as they now are.
     */
    fun penButtonDone() {
        val s = session ?: return
        pickNextShown = s.pickNext()
        val now = s.info().tool
        if (now != tool) {
            feedback()
            endRecolor()
            tool = now
            readSliders()
            currentBrush = s.currentBrush()
        }
        guide = s.guide()
    }

    /** The tablet's own three-finger gesture has been told of this run. */
    private val fingersTakenTold = TellOnce()

    /**
     * The tablet took three fingers on the canvas for a gesture of its own (see [systemTookFingers]):
     * said once, with the way to have three-finger taps, scrubs and swipes back.
     */
    fun systemTookFingers() {
        if (!fingersTakenTold.first()) return
        showNotice("The tablet took that three-finger touch: turn off its three-finger screenshot to use three fingers here.", warning = true)
    }

    /** The canvas view's ear for a pen's side button that comes as a key (true: the second), and what it did. */
    var penKeyHeard: ((second: Boolean, action: PenKeyAction) -> Unit)? = null

    /** When the pen's last event came over the canvas (the input clock, milliseconds; never: 0), for the log to tell a key that comes with it near. */
    var penHeardAt = 0L

    /** The canvas view's touch input, for what covers the canvas and passes its touches on (the guide editor). */
    var canvasTouch: ((android.view.MotionEvent) -> Boolean)? = null

    /**
     * Hides the system's bars again (set by the activity). A drag down from the top bar can show
     * them for a moment, and a second drag while they show would pull the notification shade
     * instead of the colour.
     */
    var hideSystemBars: (() -> Unit)? = null

    /** A pen's side button came as a key (see [penKeyButton]): true if a canvas took it. */
    fun penKey(second: Boolean, action: PenKeyAction = PenKeyAction.PRESSED): Boolean {
        if (screen != Screen.CANVAS || session == null) return false
        val heard = penKeyHeard ?: return false
        heard(second, action)
        return true
    }

    /** The modify button tapped: what Tap □ is set to do (open or close the eyedropper at first). */
    fun tapModify() {
        when (gestures.modifyTap()) {
            io.github.artcraftandroid.procraft.core.ModifyTap.EYEDROPPER -> pickNext = !pickNext
            io.github.artcraftandroid.procraft.core.ModifyTap.ASSIST -> toggleLayerAssist()
            io.github.artcraftandroid.procraft.core.ModifyTap.QUICK_MENU -> toggleQuickMenu(Offset(screenCentre.x, screenCentre.y))
            io.github.artcraftandroid.procraft.core.ModifyTap.COPY_PASTE -> copyPasteOpen = true
            io.github.artcraftandroid.procraft.core.ModifyTap.QUICK_SHAPE -> quickShapeLast()
            io.github.artcraftandroid.procraft.core.ModifyTap.NOTHING -> Unit
        }
    }

    /** The current layer's drawing assist turned over (Tap □ set to it), said under the top bar. */
    private fun toggleLayerAssist() {
        val s = session ?: return
        showDone(s.toggleLayerAssist())
        guide = s.guide()
        refresh()
    }

    /**
     * Whether the modify button shows lit: while the eyedropper its tap opened waits, and, Tap □ set
     * to drawing assist, while the current layer is assisted.
     */
    val modifyLit: Boolean
        get() = io.github.artcraftandroid.procraft.core.modifyLit(gestures.modifyTap(), pickNext, layers.any { it.current && it.assisted })

    /** □ is held down: a canvas touch now does what □ + Touch (or □ + Pen) is set to. */
    var modifyHeld = false
        private set

    // when □ went down, and whether a touch has used it since
    private var modifyDownAt = 0L
    private var modifyUsed = false

    fun modifyPressed() {
        modifyHeld = true
        modifyUsed = false
        modifyDownAt = android.os.SystemClock.uptimeMillis()
        session?.setModifyHeld(true)
    }

    /** □ let go: a short press nothing used is a tap ([cancelled] when the finger slid off). */
    fun modifyReleased(cancelled: Boolean) {
        modifyHeld = false
        // a touch the canvas's touches took meanwhile used it too
        if (session?.setModifyHeld(false) == true) modifyUsed = true
        if (!cancelled && !modifyUsed && android.os.SystemClock.uptimeMillis() - modifyDownAt < MODIFY_TAP_MS) tapModify()
    }

    /**
     * The side bar's centre down its edge, a share of the window's height, kept from one start to the
     * next (the same for either edge and either way up). Moved by dragging the modify button.
     */
    var sideBarCentre by mutableFloatStateOf(
        io.github.artcraftandroid.procraft.core.sideBarKeptCentre(
            interfacePrefs.getFloat(io.github.artcraftandroid.procraft.core.sideBarCentreKey(), io.github.artcraftandroid.procraft.core.sideBarFirstCentre()),
        ),
    )
        private set

    /** The window as the side bar measures it (its own points): its height, and the top bar's bottom. */
    var sideBarRoom = floatArrayOf(0f, io.github.artcraftandroid.procraft.ui.Pc.BarHeight.value)

    /** Where the side bar shows while the modify button drags it (null at its place). */
    var sideBarMoving by mutableStateOf<io.github.artcraftandroid.procraft.core.SideBarShown?>(null)
        private set

    /** The side bar was let go where it was dragged: it settles into its width, at its kept place. */
    var sideBarSettling by mutableStateOf(false)

    private val modifyPress = object : io.github.artcraftandroid.procraft.ui.ModifyPress {
        override fun pressed() = modifyPressed()

        override fun released(cancelled: Boolean) = modifyReleased(cancelled)
    }

    /**
     * A touch (pointer [id]) going down on the modify button at ([x], [y]) at [ms] (the side bar's
     * points, on the window): it presses the button, or dragged out from the bar's edge moves the bar.
     */
    fun modifyTouch(id: Long, x: Float, y: Float, ms: Long): io.github.artcraftandroid.procraft.ui.ModifyTouch {
        val (height, topBar) = sideBarRoom[0] to sideBarRoom[1]
        val drag = io.github.artcraftandroid.procraft.core.SideBarDrag(x, y, ms.toDouble(), rightHanded, height, topBar, sideBarCentre)
        val bar = object : io.github.artcraftandroid.procraft.ui.BarDrag {
            override fun moved(x: Float, y: Float, ms: Long): io.github.artcraftandroid.procraft.core.SideBarDragState {
                val shown = drag.moved(x, y, ms.toDouble())
                if (shown.state == io.github.artcraftandroid.procraft.core.SideBarDragState.MOVING) sideBarMoving = shown
                return shown.state
            }

            override fun letGo() {
                val shown = drag.letGo()
                drag.close()
                if (shown.state == io.github.artcraftandroid.procraft.core.SideBarDragState.MOVING) {
                    sideBarCentre = shown.centre
                    interfacePrefs.edit().putFloat(io.github.artcraftandroid.procraft.core.sideBarCentreKey(), shown.centre).apply()
                    sideBarSettling = true
                }
                sideBarMoving = null
            }
        }
        return io.github.artcraftandroid.procraft.ui.ModifyTouch(id, modifyPress, bar)
    }

    /** The gesture settings as the canvas's touches (in the shared core) take them. */
    fun touchSettings(): io.github.artcraftandroid.procraft.core.TouchSettings =
        tabletTouchSettings(gestures.touchSettings(rapidUndoDelay * 1000.0), penButtonActions, penButtonPlugins.map { it?.takeIf(penActionKeys::contains) })

    /** The middle of the screen (window pixels), for menus a button opens. */
    var screenCentre = Offset(800f, 1280f)

    /** Gesture controls is open. */
    var gestureControlsOpen by mutableStateOf(false)

    /** Where the middle of one of the surround grid's lines falls (window pixels), for screens drawn over the canvas. */
    var gridOrigin by mutableStateOf<androidx.compose.ui.geometry.Offset?>(null)

    /** The page Gesture controls was last on: it opens there again. */
    var gesturePage by mutableStateOf(GesturePurpose.EYEDROPPER)

    /** Canvas information is open. */
    var canvasInfoOpen by mutableStateOf(false)

    /** The artwork's facts, its time counted up to now. */
    fun artworkInfo(): io.github.artcraftandroid.procraft.core.ArtworkInfo? {
        val s = session ?: return null
        if (activeSince > 0) {
            noteTime()
            resumeTracking()
        }
        return s.artworkInfo()
    }

    /** The artwork's folder (for its size and when it was saved). */
    fun artworkFolder(): File? = artworkDir

    fun timeLapseInfo(): Pair<Int, Long> = timeLapse?.let { it.count to it.bytes() } ?: (0 to 0L)

    /** The time-lapse's video settings, kept with the artwork. */
    fun timeLapseSettings(): TimeLapseSettings = timeLapse?.settings ?: TimeLapseSettings()

    /** Renames the artwork and sets its author, from Canvas information. */
    fun changeArtworkInfo(name: String, author: String) {
        val s = session ?: return
        if (name.isNotBlank() && name.trim() != s.name()) s.setName(name.trim())
        s.setAuthor(author)
    }

    /**
     * Keeps the author's photo (the picture at [photo], when one was picked) and the [signature]
     * (strokes of x, y across its box) in the artwork's folder, off the main thread; each takes
     * the old one's place only once written whole, and a notice says which couldn't be kept.
     */
    fun keepAbout(photo: android.net.Uri?, signature: List<List<Float>>) {
        val dir = artworkDir ?: return
        viewModelScope.launch {
            val failed = withContext(Dispatchers.IO) {
                val resolver = getApplication<Application>().contentResolver
                val photoKept = photo == null || runCatching {
                    val bytes = resolver.openInputStream(photo)?.use { it.readBytes() } ?: error("no photo")
                    io.github.artcraftandroid.procraft.core.writePhoto(dir.path, bytes)
                }.isSuccess
                val signed = runCatching { io.github.artcraftandroid.procraft.core.writeSignature(dir.path, signature) }.isSuccess
                when {
                    !photoKept -> "The photo couldn't be kept."
                    !signed -> "The signature couldn't be kept."
                    else -> null
                }
            }
            failed?.let { showNotice(it, warning = true) }
        }
    }

    /** Puts the canvas in colour profile [name], its colours and the current colour turned into it. */
    fun changeProfile(name: String) {
        val s = session ?: return
        val from = s.profile()
        val rgb = colorRgb()
        if (!s.changeProfile(name)) return
        refresh()
        setRgb(io.github.artcraftandroid.procraft.core.convertColor(rgb.toUInt(), from, name).toInt())
    }

    /** Saves the open artwork where it is (the app going into the background). */
    fun saveNow() {
        val s = session ?: return
        val dir = artworkDir ?: return
        noteTime()
        keepChoices(s)
        viewModelScope.launch(Dispatchers.IO) {
            told(runCatching { s.save(dir.path) }.map { true })
            // its new picture on the home screen's widget
            io.github.artcraftandroid.procraft.gallery.RecentArtworkWidget.refresh(getApplication<Application>())
        }
    }

    /**
     * Gives [s] the app's brushes as they were kept: the library (else the edits earlier versions
     * kept), brushes shipped since joining it once, and the brushes in use. Reading the library
     * takes half a second, so callers off the main thread do this before [start].
     */
    private fun loadBrushes(s: CanvasSession) {
        // earlier versions kept the library, what had shipped and the brushes in use in preferences:
        // moved into the brushes' folder once
        if (!brushLibraryFile.exists()) {
            val kept = brushPrefs.getString(BRUSH_LIBRARY, null)
            if (kept != null && s.loadBrushLibrary(kept) && s.saveBrushLibraryFile(brushLibraryFile.path)) {
                brushPrefs.edit().remove(BRUSH_LIBRARY).apply()
            }
        }
        if (brushPrefs.contains(BRUSHES_SEEN) || brushPrefs.contains(BRUSH_CHOICES)) {
            val seen = brushPrefs.getString(BRUSHES_SEEN, null)
            val choices = brushPrefs.getString(BRUSH_CHOICES, null)
            if (io.github.artcraftandroid.procraft.core.adoptKeptBrushes(brushesDir.path, seen, choices)) {
                brushPrefs.edit().remove(BRUSHES_SEEN).remove(BRUSH_CHOICES).apply()
            }
        }
        // the library as kept, with what shipped since joining it, and the brushes in use as left;
        // else edits kept by versions before the library was
        if (!s.openBrushes(brushesDir.path)) brushPrefs.getString(BRUSH_CHANGES, null)?.let { s.applyBrushChanges(it) }
    }

    private fun start(s: CanvasSession, dir: File, brushesLoaded: Boolean = false) {
        // Gradient Map maps by the library
        s.useGradients(gradientLibrary)
        // the canvas's colours are P3 or sRGB numbers: the colour panel and swatches follow
        refreshCanvasSpace(s)
        s.setSelectionVisibility(selectionVisibility)
        s.setBrushScaling(brushOnScreen)
        s.setLightInterface(lightInterface)
        s.setInterfaceSize(interfaceShown)
        // the system's animations off: a dropped colour's fill shows at once
        s.setReduceMotion(!android.animation.ValueAnimator.areAnimatorsEnabled())
        applyPlugins(s)
        // the controls kept with this artwork, as it keeps them
        readPlugins()
        s.setInputSettings(inputStabilization, inputMotionFiltering, inputMotionExpression, inputPressureSmoothing, inputTipAttached, inputCurve.flatMap { listOf(it.x, it.y) })
        applyAppSettings(s)
        timeLapse = TimeLapse(dir).also {
            timeLapseRecording = it.recording
            timeLapseRecorded = it.count > 0
        }
        if (!brushesLoaded) loadBrushes(s)
        s.useColourHistory(colourHistory)
        session = s
        reopenedSeen = s.reopenedAfterLoss()
        val model = s.modelInfo()
        modelOpen = model != null
        textureSets = model?.textureSets ?: emptyList()
        textureSet = s.textureSet().toInt()
        modelFlat = s.modelFlat()
        paintThrough = s.paintThrough()
        submeshes = model?.submeshes ?: emptyList()
        readMeshes()
        openSubmesh = null
        submeshThumbnails.clear()
        selectionXRay = interfacePrefs.getBoolean(SELECTION_X_RAY, false)
        s.setSelectionXRay(selectionXRay)
        modelWarnings = s.takeModelWarnings().map { io.github.artcraftandroid.procraft.core.modelWarningName(it) }
        modelChannel = s.modelChannel().toInt()
        channelTileChosen = false
        channelColors.fill(null)
        channelTrayFor = null
        channelThumbnails.clear()
        modelExposure = s.modelExposure()
        modelEnvironmentShown = s.modelEnvironmentShown()
        modelLights = s.modelLights()
        lightingStudioOpen = false
        // a model is lit by the environment it was last lit by, else the default
        if (model != null) chooseEnvironment(s.modelEnvironment()?.takeIf { it in ENVIRONMENTS } ?: DEFAULT_ENVIRONMENT)
        // brush files that came while no canvas was open
        addPendingBrushes()
        pushSecondary()
        artworkDir = dir
        applyFitInsets()
        attachProjection()
        activeSince = android.os.SystemClock.elapsedRealtime()
        thumbnails.clear()
        thumbnailVersions.clear()
        keepPreviewsStillLooking(s)
        panel = Panel.NONE
        barsHidden = false
        restoreReference(s)
        transforming = false
        transformBox = null
        adjustment = null
        selecting = false
        hasSelection = false
        freehand = emptyList()
        selectionOutlines = emptyList()
        tool = ToolKind.PAINT
        applyColor()
        readSliders()
        refresh()
        brushSets = s.brushLibrary()
        readLibraries()
        currentBrush = s.currentBrush()
        screen = Screen.CANVAS
        // with the canvas shown (before, the sound had no canvas to follow and stayed off until
        // the plugins next changed)
        followStrokeSound()
        // a new artwork exists in the gallery from the start (an opened one is there already)
        if (!File(dir, "artwork.json").exists()) viewModelScope.launch(Dispatchers.IO) { runCatching { s.save(dir.path) } }
        // kept saved by the core, a few seconds after it changes, once nothing is under way that
        // saving would cut short (only the layers that changed are written); a failure told
        s.startAutosave(dir.path)
        s.setShown(inFront)
        activityLogged = null
        logActivity(true)
        failureWatch.poke()
        // a canvas the device's graphics can't draw says so (one opened from its cell, by the zoom)
        if (galleryZoom == null) viewModelScope.launch { awaitCanvasDrawn() }
    }

    fun select(tool: ToolKind) {
        feedback()
        endRecolor()
        session?.setTool(tool)
        this.tool = tool
        readSliders()
        currentBrush = session?.currentBrush()
    }

    /** A tool button: the first tap picks the tool, the next opens its brush library. */
    // the drawing guide

    fun setGuideOn(on: Boolean) {
        guide = session?.setGuideOn(on)
    }

    /**
     * Opens the guide editor (turning the guide on), the canvas moving into the middle of the
     * screen; the canvas's touches work the guide (and move the view) until it closes.
     */
    fun openGuideEditor() {
        val s = session ?: return
        endQuickShape()
        closePanels()
        if (guide?.on != true) s.setGuideOn(true)
        guide = s.guideEditBegin()
        s.setTouchGuideEditing(true)
        guideEditing = true
        followView()
    }

    fun closeGuideEditor(keep: Boolean) {
        session?.setTouchGuideEditing(false)
        guide = session?.guideEditEnd(keep)
        guideEditing = false
        symmetryOptionsOpen = false
        guideNodeMenu = null
        followView()
    }

    fun chooseGuideKind(kind: GuideType) {
        guide = session?.setGuideKind(kind)
        symmetryOptionsOpen = false
        guideNodeMenu = null
    }

    /**
     * A handle tapped in the guide editor, at [at] (window pixels): a perspective guide's point
     * ([point], its place) offers Delete, the centre of the others Reset.
     */
    data class GuideNodeMenu(val point: Int?, val at: Offset)

    /** The menu of the guide editor's handle tapped, while it shows. */
    var guideNodeMenu by mutableStateOf<GuideNodeMenu?>(null)

    /** What the guide editor's handle menu offers, picked: the point deleted, or the centre put back. */
    fun guideNodeAction(menu: GuideNodeMenu) {
        guideNodeMenu = null
        val s = session ?: return
        guide = if (menu.point != null) s.removeVanishingPoint(menu.point.toUInt()) else s.resetGuidePlace()
    }

    /** The shown kind's look, each left as it is when not given. */
    fun setGuideLook(opacity: Float? = null, thickness: Float? = null, size: Float? = null, hue: Float? = null) {
        val g = guide ?: return
        guide = session?.setGuideLook(opacity ?: g.opacity, thickness ?: g.thickness, size ?: g.size, hue ?: g.hue)
    }

    /** The shown grid's size slider moved to [at] (0..1): the core makes it a size. */
    fun setGuideSizeSlider(at: Float) {
        guide = session?.setGuideSizeSlider(at)
    }

    /** The shown grid's size typed on its keypad: [typed] so far, in [unit]. It changes at once. */
    fun setGuideLength(typed: String, unit: GuideUnit) {
        guide = session?.setGuideLength(typed, unit)
    }

    fun setGuideSymmetry(kind: SymmetryType, rotational: Boolean) {
        guide = session?.setGuideSymmetry(kind, rotational)
    }

    /** Drawing assist on the current layer. */
    fun setGuideAssisted(on: Boolean) {
        guide = session?.setGuideAssisted(on)
        refresh()
    }

    /**
     * The guide editor's canvas touched ([touched]: a touch came down, closing symmetry's options)
     * or its handle dragged: the guide as it now is (a perspective tap may have added a point).
     */
    fun guideTouched(touched: Boolean) {
        if (touched) {
            symmetryOptionsOpen = false
            guideNodeMenu = null
        }
        guide = session?.guide() ?: guide
    }

    // copy and paste, flipping, pictures

    /** Copies the current layer within the selection, to paste. */
    fun copyLayer() {
        layerCopied()?.let { clipboard = it }
        offerPaste()
    }

    /** The current layer within the selection, copied; null if nothing was. */
    private fun layerCopied(): io.github.artcraftandroid.procraft.core.ThumbnailImage? {
        if (!currentTakesChanges(copy = true)) {
            closePanels()
            return null
        }
        val copied = session?.copyLayer()
        closePanels()
        if (copied != null) showDone("Layer copied")
        return copied
    }

    fun copyCanvas() {
        val s = session ?: return
        closePanels()
        // off the main thread: the picture waits for the canvas to finish any remaking first
        viewModelScope.launch {
            val copied = withContext(Dispatchers.IO) { runCatching { s.copyCanvas() }.getOrNull() }
            clipboard = copied ?: clipboard
            offerPaste()
            if (copied != null) showDone("Canvas copied")
        }
    }

    /** Cuts the current layer within the selection, to paste. */
    fun cutLayer() {
        layerCut()?.let { clipboard = it }
        offerPaste()
    }

    /** The current layer within the selection, cut; null if nothing was. */
    private fun layerCut(): io.github.artcraftandroid.procraft.core.ThumbnailImage? {
        if (!currentTakesChanges(cut = true)) {
            closePanels()
            return null
        }
        val cut = session?.cutLayer()
        closePanels()
        refresh()
        if (cut != null) showDone("Layer cut")
        return cut
    }

    /**
     * What was cut or copied last, here or in another app, on a new layer; a [private] one is left
     * out of the gallery's thumbnail. Another app's picture comes in as an inserted one does, ready
     * to transform.
     */
    fun paste(private: Boolean = false) {
        // a picture copied after the last copy here goes first (only then is the clip itself read)
        val kinds = runCatching { systemClipboard?.primaryClipDescription }.getOrNull()
        if (kinds != null && isPicture(kinds) && pastesSystemPicture(false, kinds.timestamp, clipboard != null, clipboardAt, clipPutAt)) {
            val uri = runCatching { systemClipboard?.primaryClip }.getOrNull()?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
            if (uri != null && uri != clipUri) {
                pastePicture(uri, private)
                return
            }
        }
        paste(clipboard ?: return, private)
    }

    /** Whether the picture at [uri] can be read (another app's, which the system may not let this one have). */
    private fun readable(uri: android.net.Uri): Boolean = runCatching {
        getApplication<Application>().contentResolver.openInputStream(uri)?.use { it.read() >= 0 } ?: false
    }.getOrDefault(false)

    /**
     * Another app's picture at [uri], pasted: into the current mask if a plugin says so, else as an
     * inserted picture. One that can't be read leaves the copy made here to paste, if there is one.
     */
    private fun pastePicture(uri: android.net.Uri, private: Boolean) {
        val s = session ?: return
        closePanels()
        val own = clipboard
        viewModelScope.launch {
            if (own != null && !withContext(Dispatchers.IO) { readable(uri) }) {
                paste(own, private)
                return@launch
            }
            // a mask that takes what is pasted has no use for a copy of the picture
            if (!private && !(modelOpen && !modelFlat) && s.pastesIntoMask()) {
                val image = withContext(Dispatchers.IO) { decodePicture(uri, io.github.artcraftandroid.procraft.ui.CanvasSpace.p3) }
                if (image != null && withContext(Dispatchers.Default) { s.pastePictureIntoMask(image) }) {
                    refresh()
                    return@launch
                }
            }
            insertPictureNow(uri, private, transform = true)
        }
    }

    /**
     * A copy ([image]) on a new layer, ready to move (Transform on) as a picture brought in is; a
     * [private] one is left out of the gallery's thumbnail. A copy of what is selected put back at
     * once ([fromSelection]: Cut & Paste, Duplicate) is named for it and just placed.
     */
    private fun paste(image: io.github.artcraftandroid.procraft.core.ThumbnailImage, private: Boolean, fromSelection: Boolean = false) {
        val s = session
        // on a model it is placed on the surface, not in the texture
        if (s != null && modelOpen && !modelFlat) {
            closePanels()
            if (s.modelPictureBegin(image, false)) readModelPicture() else message = noRoom()
            refresh()
            return
        }
        // through a plugin it takes a moment on a big canvas: the screen doesn't wait for it
        if (!private && s?.pastesIntoMask() == true) {
            closePanels()
            viewModelScope.launch {
                if (withContext(Dispatchers.Default) { s.paste(image) } == null) message = noRoom()
                refresh()
            }
            return
        }
        // a move under way is kept first: the new layer is what moves next
        if (!fromSelection && transforming) endTransform(true)
        val pasted = when {
            fromSelection -> s?.pasteFromSelection(image)
            private -> s?.pastePrivate(image)
            else -> s?.paste(image)
        }
        if (pasted == null) message = noRoom()
        closePanels()
        refresh()
        if (layersShown) refreshThumbnails()
        if (pasted != null && !fromSelection) toggleTransform()
    }

    /** Layer Select: the layers drawn under a point (top first), listed there to choose from. */
    var layerChoice by mutableStateOf<Pair<Offset, List<ULong>>?>(null)

    /** Layer Select at window point [at]: the top layer drawn there becomes current, the others listed. */
    fun layerSelectAt(at: Offset) {
        // on a model, the mesh there is picked
        if (modelOpen && !modelFlat) {
            val said = session?.pickSubmeshAt(at.x, at.y) ?: return
            readMeshes()
            openSubmesh = activeSubmeshes.firstOrNull()
            textureSet = session?.textureSet()?.toInt() ?: textureSet
            refresh()
            showDone(said)
            return
        }
        val s = session ?: return
        // read back from the GPU off the main thread, as a finger set to pick layers asks on every touch
        viewModelScope.launch {
            val ids = withContext(Dispatchers.Default) { s.layersAt(at.x, at.y) }
            if (session !== s) return@launch
            if (ids.isEmpty()) {
                message = "Nothing is drawn there."
                return@launch
            }
            selectLayer(ids.first())
            layerChoice = if (ids.size > 1) at to ids else null
        }
    }

    /** The QuickMenu, open around this window point. */
    var quickMenuAt by mutableStateOf<Offset?>(null)

    /** The QuickMenu's menus, oldest first: each a name and six buttons, clockwise from the top, each set to an action (a hold changes it). */
    var quickMenus by mutableStateOf(
        io.github.artcraftandroid.procraft.core.quickMenus(interfacePrefs.getString(QUICK_MENUS, null), interfacePrefs.getString(QUICK_MENU, null)),
    )
        private set

    /** The menu kept as the active one. */
    var quickMenuActive by mutableStateOf(interfacePrefs.getInt(QUICK_MENU_ACTIVE, 0).coerceIn(0, quickMenus.size - 1))
        private set

    /** The menu the ring shows this time: a menu just added shows without becoming the active one. */
    var quickMenuShown by mutableStateOf(quickMenuActive)
        private set

    /** The buttons the ring shows. */
    val quickMenuSlots: List<QuickAction> get() = quickMenus.getOrNull(quickMenuShown)?.slots.orEmpty()

    fun setQuickSlot(i: Int, a: QuickAction) = setQuickSlot(i, a, 0uL)

    /** Sets button [i] of the ring to give brush [b] to the current tool. */
    fun setQuickSlotBrush(i: Int, b: BrushInfo) {
        val s = session ?: return
        val key = s.quickBrushKey(b.set, b.index)
        if (key == 0uL) return
        setQuickSlot(i, QuickAction.BRUSHES, key)
        // the library keeps the brush's key, following it about
        keepChoices(s)
    }

    private fun setQuickSlot(i: Int, a: QuickAction, brush: ULong) {
        val menu = quickMenus.getOrNull(quickMenuShown) ?: return
        if (i !in menu.slots.indices) return
        val brushes = MutableList(menu.slots.size) { menu.brushes.getOrElse(it) { 0uL } }.also { it[i] = brush }
        val slots = menu.slots.toMutableList().also { it[i] = a }
        quickMenus = quickMenus.toMutableList().also { it[quickMenuShown] = menu.copy(slots = slots, brushes = brushes) }
        keepQuickMenus()
    }

    /** The brush button [i] of the ring gives the current tool, if it is set to one still in the library. */
    fun quickSlotBrush(i: Int): BrushInfo? {
        val menu = quickMenus.getOrNull(quickMenuShown) ?: return null
        val key = menu.brushes.getOrElse(i) { 0uL }
        if (menu.slots.getOrNull(i) != QuickAction.BRUSHES || key == 0uL) return null
        return session?.quickBrush(key)
    }

    /** What button [i] of the ring says: the brush's name when it is set to one. */
    fun quickSlotLabel(i: Int): String = quickSlotBrush(i)?.name ?: quickMenuSlots.getOrNull(i)?.button.orEmpty()

    /** Runs button [i] of the ring: its brush given to the current tool, else its action. */
    fun runQuickSlot(i: Int, at: Offset) {
        quickSlotBrush(i)?.let {
            chooseBrush(it)
            return
        }
        quickMenuSlots.getOrNull(i)?.let { runQuickByPerson(it, at) }
    }

    /** Adds a menu ("QuickMenu N", every button No Action) and shows it; the active one stays until a menu is chosen. Returns its index. */
    fun addQuickMenu(): Int {
        quickMenus = io.github.artcraftandroid.procraft.core.quickMenuAdded(quickMenus)
        quickMenuShown = quickMenus.size - 1
        keepQuickMenus()
        return quickMenuShown
    }

    /** Makes menu [i] the active one and shows it. */
    fun chooseQuickMenu(i: Int) {
        if (i !in quickMenus.indices) return
        quickMenuActive = i
        quickMenuShown = i
        keepQuickMenus()
    }

    /** Names menu [i] [name] (left empty, it keeps its name). */
    fun renameQuickMenu(i: Int, name: String) {
        if (i !in quickMenus.indices) return
        quickMenus = io.github.artcraftandroid.procraft.core.quickMenuRenamed(quickMenus, i.toUInt(), name)
        keepQuickMenus()
    }

    /** Deletes menu [i] (never the last one left); the ring shows the one before it if it showed it. */
    fun deleteQuickMenu(i: Int) {
        if (quickMenus.size < 2 || i !in quickMenus.indices) return
        quickMenus = quickMenus.toMutableList().also { it.removeAt(i) }
        quickMenuActive = io.github.artcraftandroid.procraft.core.quickMenuActiveAfter(quickMenuActive.toUInt(), i.toUInt()).toInt()
        quickMenuShown = io.github.artcraftandroid.procraft.core.quickMenuActiveAfter(quickMenuShown.toUInt(), i.toUInt()).toInt()
        keepQuickMenus()
    }

    private fun keepQuickMenus() {
        interfacePrefs.edit()
            .putString(QUICK_MENUS, io.github.artcraftandroid.procraft.core.quickMenusSaved(quickMenus))
            .putInt(QUICK_MENU_ACTIVE, quickMenuActive)
            .apply()
    }

    /**
     * Pen buttons: what the pen's first and second side buttons are set to do, a QuickMenu action
     * each, or null to do what Gesture controls say (as they start).
     */
    var penButtonActions by mutableStateOf(io.github.artcraftandroid.procraft.core.penButtonActions(interfacePrefs.getString(PEN_BUTTONS, null)))
        private set

    /**
     * Pen buttons: the plugins' actions (`<id>.<key>`) the pen's first and second buttons are set to
     * run, in place of [penButtonActions]; null for none. One runs only while its plugin is on.
     */
    var penButtonPlugins by mutableStateOf(io.github.artcraftandroid.procraft.core.penButtonPluginActions(interfacePrefs.getString(PEN_BUTTONS, null)))
        private set

    /** The keys of the plugins' actions a pen button can run now: those of the plugins on. */
    private var penActionKeys: Set<String> = emptySet()

    /** Sets the pen's [second] button (else its first) to do [a] (null: what Gesture controls say). */
    fun setPenButtonAction(second: Boolean, a: QuickAction?) {
        val i = if (second) 1 else 0
        penButtonActions = penButtonActions.toMutableList().also { if (i in it.indices) it[i] = a }
        penButtonPlugins = penButtonPlugins.toMutableList().also { if (i in it.indices) it[i] = null }
        keepPenButtons()
    }

    /** Sets the pen's [second] button (else its first) to run the plugin's action [key]. */
    fun setPenButtonPlugin(second: Boolean, key: String) {
        val i = if (second) 1 else 0
        penButtonPlugins = penButtonPlugins.toMutableList().also { if (i in it.indices) it[i] = key }
        penButtonActions = penButtonActions.toMutableList().also { if (i in it.indices) it[i] = null }
        keepPenButtons()
    }

    private fun keepPenButtons() {
        val kept = io.github.artcraftandroid.procraft.core.penButtonsSaved(penButtonActions, penButtonPlugins)
        interfacePrefs.edit().putString(PEN_BUTTONS, kept).apply()
    }

    /**
     * A [press] of a hardware keyboard on the canvas (its key as the shared shortcuts name it,
     * crates/core keys.rs, which say what it does): true if it is a shortcut, done (as a plugin
     * rebinding keys takes it), or the key a plugin's panel asked for. Typing in a text field never
     * comes here. A key held down presses again ([repeat]): that only moves the view, as a plugin's
     * key for one of its own moves does.
     */
    internal fun keyShortcut(press: KeyPress, repeat: Boolean = false): Boolean {
        if (screen != Screen.CANVAS || session == null) return false
        val (name, command, shift, alt) = press
        if (pluginPanel?.keyPress == true) {
            if (repeat) return false
            pluginPanelKey(io.github.artcraftandroid.procraft.core.KeyCombo(name, command, shift, alt))
            return true
        }
        // the arrows move what is transformed, or the strokes the selection takes
        val nudges = transforming || takenBox.isNotEmpty()
        val shortcut = plugins.keyShortcut(name, command, shift, alt, nudges) ?: return pluginPress(press, repeat)
        if (repeat && !movesView(shortcut)) return false
        throughPlugins(io.github.artcraftandroid.procraft.core.AppCommand.Key(shortcut)) { runKeyShortcut(shortcut) }
        return true
    }

    /** Does what keyboard shortcut [shortcut] says: a key pressed, or a plugin running its command. */
    private fun runKeyShortcut(shortcut: KeyShortcut) {
        when (shortcut) {
            KeyShortcut.Undo -> undo()
            KeyShortcut.Redo -> redo()
            KeyShortcut.CopyLayer -> copyLayer()
            KeyShortcut.CutLayer -> cutLayer()
            KeyShortcut.Paste -> paste()
            KeyShortcut.Paint -> toolKey(ToolKind.PAINT)
            KeyShortcut.Erase -> toolKey(ToolKind.ERASE)
            KeyShortcut.Eyedropper -> pickNext = !pickNext
            KeyShortcut.Selection -> toggleSelecting()
            KeyShortcut.Transform -> toggleTransform()
            KeyShortcut.HueSaturationBrightness -> startAdjustment(Adjustment.HSB)
            KeyShortcut.Colours -> toggle(Panel.COLOR)
            KeyShortcut.Actions -> toggle(Panel.ACTIONS)
            KeyShortcut.Layers -> toggle(Panel.LAYERS)
            KeyShortcut.SwapColours -> swapColors()
            KeyShortcut.Deselect -> clearSelection()
            KeyShortcut.DuplicateLayer -> duplicateCurrent()
            KeyShortcut.Interface -> toggleBars()
            KeyShortcut.ClearLayer -> clearCurrentLayer()
            KeyShortcut.CopyCanvas -> runQuickAction(QuickAction.COPY_CANVAS, screenCentre)
            KeyShortcut.ColourBalance -> runQuickAction(QuickAction.COLOR_BALANCE, screenCentre)
            KeyShortcut.PerspectiveGuide -> runQuickAction(QuickAction.GUIDE_PERSPECTIVE, screenCentre)
            KeyShortcut.QuickMenu -> toggleQuickMenu(screenCentre)
            KeyShortcut.GreyView -> session?.let { it.setGreyView(!it.greyView()) }
            is KeyShortcut.BrushSize -> changeSize((size + shortcut.by).coerceIn(0f, 1f))
            is KeyShortcut.Nudge -> if (transforming) {
                session?.transformArrow(shortcut.dx, shortcut.dy)?.let { transformMoved(it) }
            } else if (session?.nudgePluginItems(shortcut.dx, shortcut.dy) == true) {
                refresh()
            }
            // the view's own moves, which a plugin gives keys to
            is KeyShortcut.ZoomView, is KeyShortcut.TurnView, is KeyShortcut.PanView -> {
                session?.keyView(shortcut)
                refreshView()
            }
            KeyShortcut.FitView -> {
                session?.keyView(shortcut)
                followView()
            }
        }
    }

    /** A press none of the app's shortcuts take, as a plugin gives it one of its switches (flipped, kept as the card keeps it) or actions (run as its row runs it); false if no plugin's. */
    private fun pluginPress(press: KeyPress, repeat: Boolean): Boolean {
        if (repeat) return false
        val (name, command, shift, alt) = press
        // as a plugin rebinding keys takes it (it may make it no press at all)
        val taken = plugins.keyPress(io.github.artcraftandroid.procraft.core.KeyCombo(name, command, shift, alt)) ?: return false
        when (val pressed = plugins.pluginPress(taken) ?: return false) {
            is io.github.artcraftandroid.procraft.core.PluginPressed.Switched -> {
                val control = pressed.control
                if (control is io.github.artcraftandroid.procraft.core.PluginControl.Switch) {
                    interfacePrefs.edit().putBoolean(control.control.key, control.control.on).apply()
                }
                pluginsChanged()
            }
            is io.github.artcraftandroid.procraft.core.PluginPressed.Action -> runPluginAction(pressed.key)
        }
        return true
    }

    /** Whether [shortcut] moves the view by a step, which a key held down does again and again. */
    private fun movesView(shortcut: KeyShortcut) =
        shortcut is KeyShortcut.ZoomView || shortcut is KeyShortcut.TurnView || shortcut is KeyShortcut.PanView

    /** The key [press] a plugin's panel asked for: told to the plugin off the main thread (it acts as a touch on the panel does), the panel shown as it answers. It asked for that press alone. */
    private fun pluginPanelKey(press: io.github.artcraftandroid.procraft.core.KeyCombo) {
        val s = session ?: return
        pluginPanel = pluginPanel?.copy(keyPress = false)
        viewModelScope.launch {
            withContext(Dispatchers.Default) { plugins.panelKey(press, s) }
            pluginPanel = plugins.panel()
            s.takeFailure()?.let { showNotice(it) }
            readPlugins()
            refresh()
        }
    }

    /** Alt on a hardware keyboard went down or up: held it is □ held; it taps nothing, being in the system's own shortcuts. */
    fun modifyKey(down: Boolean): Boolean {
        if (screen != Screen.CANVAS || session == null) return false
        if (down) modifyPressed() else modifyReleased(true)
        return true
    }

    /** Does [a] as a person asked for it (a QuickMenu button, a pen's button) at window point [at]: through the plugins stepping in on the app's commands. */
    fun runQuickByPerson(a: QuickAction, at: Offset) =
        throughPlugins(io.github.artcraftandroid.procraft.core.AppCommand.Quick(a, at.x, at.y)) { runQuickAction(a, at) }

    /** Undo as a person asked for it (a two-finger tap, a button): through the plugins stepping in on the app's commands, as Undo's QuickMenu button. */
    fun undoByPerson() = throughPlugins(io.github.artcraftandroid.procraft.core.AppCommand.Quick(QuickAction.UNDO, 0f, 0f)) { undo() }

    /** Redo as a person asked for it (a three-finger tap, a button): through the plugins stepping in on the app's commands, as Redo's QuickMenu button. */
    fun redoByPerson() = throughPlugins(io.github.artcraftandroid.procraft.core.AppCommand.Quick(QuickAction.REDO, 0f, 0f)) { redo() }

    /** A command a person ran ([run] does it): the plugins stepping in on it told, and the app's own done unless one replaced it (then it comes back with the plugins' commands if it goes ahead after all). */
    private fun throughPlugins(command: io.github.artcraftandroid.procraft.core.AppCommand, run: () -> Unit) {
        if (!plugins.dispatch(command)) return
        run()
        plugins.commandDone(command)
    }

    /** Does [a], a QuickMenu button opened at window point [at]. */
    fun runQuickAction(a: QuickAction, at: Offset) {
        val current = layers.firstOrNull { it.current }
        a.adjustment?.let {
            startAdjustment(it)
            return
        }
        when (a) {
            QuickAction.NEW_LAYER -> addLayer()
            QuickAction.DUPLICATE_LAYER -> current?.let(::duplicate)
            QuickAction.DELETE_LAYER -> current?.let(::delete)
            QuickAction.MERGE_DOWN -> current?.let(::mergeDown)
            QuickAction.CLEAR_LAYER -> clearCurrentLayer()
            QuickAction.FILL_LAYER -> current?.let(::fillLayer)
            QuickAction.SELECT_LAYER -> current?.let(::selectLayerContents)
            QuickAction.ALPHA_LOCK -> current?.let(::toggleAlphaLock)
            QuickAction.LAYER_VISIBILITY -> current?.let(::toggleVisible)
            QuickAction.LAYER_OPACITY -> startLayerOpacity()
            QuickAction.SOLO -> current?.let(::toggleSolo)
            QuickAction.COPY -> copyLayer()
            QuickAction.COPY_CANVAS -> copyCanvas()
            QuickAction.CUT -> cutLayer()
            QuickAction.PASTE -> paste()
            QuickAction.COPY_PASTE_MENU -> copyPasteOpen = true
            QuickAction.FLIP_HORIZONTAL -> flipCanvas(horizontal = true)
            QuickAction.FLIP_VERTICAL -> flipCanvas(horizontal = false)
            QuickAction.UNDO -> undo()
            QuickAction.REDO -> redo()
            QuickAction.PAINT -> select(ToolKind.PAINT)
            QuickAction.SMUDGE -> select(ToolKind.SMUDGE)
            QuickAction.ERASE -> select(ToolKind.ERASE)
            QuickAction.EYEDROPPER -> pickNext = true
            QuickAction.SWAP_COLORS -> previousColor()
            QuickAction.PREVIOUS_BRUSH -> previousBrush()
            QuickAction.SELECTION -> toggleSelecting()
            QuickAction.TRANSFORM -> toggleTransform()
            QuickAction.ADJUSTMENTS -> adjustmentsPressed()
            QuickAction.LIQUIFY -> startAdjustment(Adjustment.LIQUIFY)
            QuickAction.CLONE -> startAdjustment(Adjustment.CLONE)
            QuickAction.COLORS -> toggle(Panel.COLOR)
            QuickAction.LAYERS -> toggle(Panel.LAYERS)
            QuickAction.BRUSHES -> toggle(Panel.BRUSHES)
            QuickAction.INTERFACE -> toggleBars()
            QuickAction.FIT_CANVAS -> settleToFit()
            QuickAction.ACTUAL_SIZE -> {
                session?.settleToActualSize()
                followView()
            }
            QuickAction.ADD_TEXT -> addText()
            QuickAction.QUICKSHAPE -> quickShapeLast()
            QuickAction.QUICKSHAPE_ON -> gestures.set(GesturePurpose.QUICKSHAPE, "DRAW_HOLD", !gestures.isOn(GesturePurpose.QUICKSHAPE, "DRAW_HOLD"))
            QuickAction.LAYER_SELECT -> layerSelectAt(at)
            QuickAction.GUIDE2D -> toggleGuideKind(GuideType.GRID)
            QuickAction.GUIDE_ISOMETRIC -> toggleGuideKind(GuideType.ISOMETRIC)
            QuickAction.GUIDE_PERSPECTIVE -> toggleGuideKind(GuideType.PERSPECTIVE)
            QuickAction.GUIDE_SYMMETRY -> toggleGuideKind(GuideType.SYMMETRY)
            QuickAction.DRAWING_ASSIST -> guide?.let { setGuideAssisted(!it.assisted) }
            QuickAction.ANIMATION_ASSIST -> changeAnimationAssist(!(animation != null && animation?.pages == false))
            QuickAction.PAGE_ASSIST -> changePageAssist(animation?.pages != true)
            QuickAction.NEXT_FRAME -> stepFrame(1)
            QuickAction.PREVIOUS_FRAME -> stepFrame(-1)
            QuickAction.ONION_SKIN -> toggleOnionSkin()
            QuickAction.BRUSH_SCALING -> changeBrushScaling(!brushOnScreen)
            QuickAction.PROJECT_CANVAS -> changeProjectCanvas(!projectCanvas)
            QuickAction.REFERENCE -> changeReferenceOn(!referenceOn)
            QuickAction.COMPANION_MOVE -> toggleCompanionMode(CompanionMode.MOVE)
            QuickAction.COMPANION_ZOOM -> toggleCompanionMode(CompanionMode.ZOOM)
            QuickAction.RECOLOR -> toggleRecolor()
            // nothing, and the adjustments (done above)
            else -> Unit
        }
    }

    /** The drawing guide on as [kind], or off if it already is that. */
    private fun toggleGuideKind(kind: GuideType) {
        val g = guide
        if (g?.on == true && g.kind == kind) {
            setGuideOn(false)
            return
        }
        if (g?.on != true) setGuideOn(true)
        chooseGuideKind(kind)
    }

    /** Animation Assist's next or previous frame drawn on ([by] frames along), staying in its frames. */
    private fun stepFrame(by: Int) {
        val at = currentFrame ?: return
        val to = (at + by).coerceIn(0, animationFrames.size - 1)
        if (to != at) tapFrame(to)
    }

    /** How many onion skin frames there were before they were last turned off. */
    private var onionKept = 1u

    /** Onion skins off, or back to as many as they were. */
    private fun toggleOnionSkin() {
        changeAnimation {
            if (it.onionFrames > 0u) {
                onionKept = it.onionFrames
                it.copy(onionFrames = 0u)
            } else {
                it.copy(onionFrames = onionKept)
            }
        }
    }

    /** Layer [l] shown alone, or, already alone, every layer again; a message says which (the core's words). */
    fun toggleSolo(l: LayerInfo) {
        var said: String? = null
        // the other rows' boxes show them hidden while it is alone
        layerChange(thumbs = false) { said = it.holdVisibility(l.id) }
        said?.let { showDone(it) }
    }

    // Layer opacity: a drag across the canvas changes the current layer's opacity, read in the band
    // under the top bar

    /** The layer whose opacity a drag changes, while the mode is on. */
    var opacityLayer by mutableStateOf<LayerInfo?>(null)
        private set

    /** Its opacity as it is being dragged. */
    var opacityValue by mutableFloatStateOf(1f)
        private set

    fun startLayerOpacity() {
        val l = layers.firstOrNull { it.current } ?: return
        if (l.kind != LayerType.PAINT && l.kind != LayerType.GROUP) return
        switchModes(ModeButton.LayerOpacity)
        closePanels()
        opacityLayer = l
        opacityValue = l.opacity
        // the shared touches drag it, each drag one undo step
        session?.setTouchLayerOpacity(l.id)
    }

    /** The shared touches dragged the opacity: shown as it is; let go ([ended]), the layers read again. */
    fun layerOpacityTouched(ended: Boolean) {
        val s = session ?: return
        s.touchLayerOpacity()?.let { opacityValue = it }
        if (ended) refresh()
    }

    fun endLayerOpacity() {
        if (opacityLayer != null) session?.setTouchLayerOpacity(null)
        opacityLayer = null
    }

    /** Does what a gesture set to the QuickMenu does: opens it at [at], or closes it if open. */
    fun toggleQuickMenu(at: Offset) {
        if (quickMenuAt == null) quickMenuShown = quickMenuActive
        quickMenuAt = if (quickMenuAt == null) at else null
        quickMenuAimed = null
    }

    /**
     * Where the QuickMenu's ring is drawn while its buttons take aim (none while a button's Set
     * Action or the menus' list shows): set by the ring as it lays out.
     */
    var quickRing: QuickRing? = null

    /** The button the touch that opened the QuickMenu aims at (it shows pressed). */
    var quickMenuAimed by mutableStateOf<Int?>(null)
        private set

    /** The touch that opened the QuickMenu, still down, is at window point [at]. */
    fun aimQuickMenu(at: Offset) {
        val opened = quickMenuAt
        quickMenuAimed = if (opened == null) null else quickRing?.aim(at, opened)
    }

    /**
     * That touch let go at window point [at]: the button it aims at is tapped, which closes the
     * menu; aiming at none (a tap), the menu stays open. Called off ([run] false), nothing is tapped.
     */
    fun quickMenuLetGo(at: Offset, run: Boolean) {
        aimQuickMenu(at)
        val slot = quickMenuAimed.takeIf { run }
        quickMenuAimed = null
        val opened = quickMenuAt ?: return
        if (slot == null) return
        quickMenuAt = null
        runQuickSlot(slot, opened)
    }

    /** The Copy & Paste panel (three fingers swiped down) is open. */
    var copyPasteOpen by mutableStateOf(false)

    /** Cut & Paste: what is selected (or the layer) cut out and put back as a new layer; what is on the clipboard stays there. */
    fun cutAndPaste() {
        layerCut()?.let { paste(it, private = false, fromSelection = true) }
    }

    /** Duplicate: the selection copied to a new layer (what is on the clipboard stays there), or without one the current layer. */
    fun duplicateCurrent() {
        if (hasSelection) {
            layerCopied()?.let { paste(it, private = false, fromSelection = true) }
        } else {
            layers.firstOrNull { it.current }?.let(::duplicate)
        }
    }

    fun flipCanvas(horizontal: Boolean) {
        endQuickShape()
        session?.flipCanvas(horizontal)
        refresh()
    }

    /**
     * A photo or picture file comes in as a new layer, fitted to the canvas, ready to transform; a
     * [private] one is left out of the gallery's thumbnail.
     */
    fun insertPicture(uri: android.net.Uri, private: Boolean = false) {
        if (session == null) return
        closePanels()
        val type = getApplication<Application>().contentResolver.getType(uri)
        if (type?.startsWith("video/") == true) {
            insertFrames(uri, private)
            return
        }
        viewModelScope.launch { insertPictureNow(uri, private, transform = true) }
    }

    /**
     * Files dragged onto the canvas from another app: a picture or a video comes in as
     * [insertPicture] puts it, a picture alone ready to transform (several each on a new layer of
     * their own, one after another, a video's as its frames); other files' brushes join the
     * library.
     */
    fun dropOnCanvas(uris: List<android.net.Uri>) {
        if (session == null || uris.isEmpty()) return
        val resolver = getApplication<Application>().contentResolver
        val types = uris.associateWith { runCatching { resolver.getType(it) }.getOrNull().orEmpty() }
        val video = { uri: android.net.Uri -> types[uri]?.startsWith("video/") == true }
        val (inserted, others) = uris.partition { types[it]?.startsWith("image/") == true || video(it) }
        others.forEach(::importBrushes)
        if (inserted.isEmpty()) return
        if (transforming) endTransform(true)
        closePanels()
        viewModelScope.launch {
            for (uri in inserted) {
                val came = if (video(uri)) insertFramesNow(uri, private = false) else insertPictureNow(uri, private = false, transform = inserted.size == 1)
                if (!came) break
            }
        }
    }

    /**
     * The picture at [uri] on a new layer, fitted to the canvas (a moving GIF's frames on the
     * timeline instead), then with [transform] ready to transform; false, and a message, if it
     * couldn't be.
     */
    private suspend fun insertPictureNow(uri: android.net.Uri, private: Boolean, transform: Boolean): Boolean {
        val s = session ?: return false
        val resolver = getApplication<Application>().contentResolver
        val type = withContext(Dispatchers.IO) { runCatching { resolver.getType(uri) }.getOrNull() }
        // a moving GIF: its frames, as a video's (a still one is a picture)
        if (type == "image/gif" || withContext(Dispatchers.IO) { fileName(uri) }?.endsWith(".gif", ignoreCase = true) == true) {
            val bytes = withContext(Dispatchers.IO) { runCatching { resolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
            val done = bytes?.let { withContext(Dispatchers.Default) { runCatching { s.insertGifFrames(it, private) }.getOrNull() } }
            if (done != null) {
                if (done.added == 0u) {
                    message = if (done.full) noRoom() else "This picture can't be opened."
                    return false
                }
                refresh()
                showDone("Frames saved to timeline")
                if (done.full) message = noRoom()
                return !done.full
            }
        }
        val image = withContext(Dispatchers.IO) { decodePicture(uri, io.github.artcraftandroid.procraft.ui.CanvasSpace.p3) }
        if (image == null) {
            message = "This picture can't be opened."
            return false
        }
        // on a model it is placed on the surface, not in the texture
        if (modelOpen && !modelFlat) {
            if (!s.modelPictureBegin(image, true)) {
                message = noRoom()
                return false
            }
            readModelPicture()
            refresh()
            return true
        }
        if (s.insertImage(image, private) == null) {
            message = noRoom()
            return false
        }
        refresh()
        if (transform) toggleTransform()
        return true
    }

    /** The corners of a picture being placed on a model, on the window (x, y pairs), while one is. */
    var modelPictureBox by mutableStateOf<List<Float>?>(null)
        private set

    fun readModelPicture() {
        modelPictureBox = session?.modelPictureBox()
    }

    fun flipModelPicture(horizontal: Boolean) {
        session?.modelPictureFlip(horizontal)
    }

    /** Turns the picture being placed by an eighth of a turn. */
    fun turnModelPicture() {
        session?.modelPictureMove(0f, 0f, 1f, Math.PI.toFloat() / 4f)
    }

    fun resetModelPicture() {
        session?.modelPictureReset()
    }

    /** Ends placing a picture on a model: it stays ([keep]) or goes, and its layer with it. */
    fun endModelPicture(keep: Boolean) {
        session?.modelPictureEnd(keep)
        modelPictureBox = null
        refresh()
    }

    /**
     * A video's frames come in as layers above the current one, each fitted to the canvas, at the
     * animation's frame rate (or its first one's), for as many as there is room; Animation Assist
     * comes on with them in its timeline.
     */
    private fun insertFrames(uri: android.net.Uri, private: Boolean) {
        viewModelScope.launch { insertFramesNow(uri, private) }
    }

    /** [insertFrames] done here; whether any frame came in. */
    private suspend fun insertFramesNow(uri: android.net.Uri, private: Boolean): Boolean {
        val s = session ?: return false
        val fps = (animation?.fps?.toInt() ?: DEFAULT_FPS).coerceIn(1, 60)
        var added = 0
        var full = false
        withContext(Dispatchers.IO) {
            val retriever = android.media.MediaMetadataRetriever()
            try {
                retriever.setDataSource(getApplication<Application>(), uri)
                val ms = retriever.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L
                val count = (ms * fps / 1000L).toInt().coerceIn(1, MAX_VIDEO_FRAMES)
                for (i in 0 until count) {
                    val us = i * 1_000_000L / fps
                    val frame = retriever.getFrameAtTime(us, android.media.MediaMetadataRetriever.OPTION_CLOSEST) ?: continue
                    val image = frameImage(frame)
                    frame.recycle()
                    if (s.insertFrame(image, private) == null) {
                        full = true
                        break
                    }
                    added++
                }
            } catch (e: Exception) {
                AppLog.e("ProCraft", "a video's frames", e)
            } finally {
                retriever.release()
            }
        }
        if (added == 0) {
            message = if (full) noRoom() else "This video can't be opened."
            return false
        }
        if (animation == null || animation?.pages == true) changeAnimationAssist(true) else refresh()
        showDone("Frames saved to timeline")
        if (full) message = noRoom()
        return true
    }

    /** A video frame's straight RGBA pixels, at most [MAX_PICTURE] on a side. */
    private fun frameImage(frame: Bitmap): io.github.artcraftandroid.procraft.core.ThumbnailImage {
        val scale = minOf(1f, MAX_PICTURE / maxOf(frame.width, frame.height).toFloat())
        val sized = if (scale < 1f) Bitmap.createScaledBitmap(frame, (frame.width * scale).roundToInt().coerceAtLeast(1), (frame.height * scale).roundToInt().coerceAtLeast(1), true) else frame
        val argb = if (sized.config == Bitmap.Config.ARGB_8888) sized else sized.copy(Bitmap.Config.ARGB_8888, false)
        val buffer = ByteBuffer.allocate(argb.width * argb.height * 4)
        // frames are opaque, so premultiplied and straight are the same
        argb.copyPixelsToBuffer(buffer)
        val image = io.github.artcraftandroid.procraft.core.ThumbnailImage(argb.width.toUInt(), argb.height.toUInt(), buffer.array())
        if (argb !== frame) argb.recycle()
        if (sized !== frame && sized !== argb) sized.recycle()
        return image
    }

    /** Whether the picture at [uri] is in Display P3. */
    private fun pictureIsP3(uri: android.net.Uri): Boolean = runCatching {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        getApplication<Application>().contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        bounds.outColorSpace == android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.DISPLAY_P3)
    }.getOrDefault(false)

    /**
     * A picture's straight RGBA pixels, at most [MAX_PICTURE] pixels on a side, its colours turned
     * into Display P3 ([p3]) or sRGB.
     */
    private fun decodePicture(uri: android.net.Uri, p3: Boolean): io.github.artcraftandroid.procraft.core.ThumbnailImage? = runCatching {
        val resolver = getApplication<Application>().contentResolver
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        val sample = halvingsToFit(bounds.outWidth, bounds.outHeight, MAX_PICTURE)
        val options = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPremultiplied = false
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inPreferredColorSpace = android.graphics.ColorSpace.get(if (p3) android.graphics.ColorSpace.Named.DISPLAY_P3 else android.graphics.ColorSpace.Named.SRGB)
        }
        val bitmap = resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) } ?: return null
        val buffer = ByteBuffer.allocate(bitmap.width * bitmap.height * 4)
        bitmap.copyPixelsToBuffer(buffer)
        io.github.artcraftandroid.procraft.core.ThumbnailImage(bitmap.width.toUInt(), bitmap.height.toUInt(), buffer.array())
    }.getOrNull()

    // QuickShape

    /** What a stroke snapped to, for the band under the top bar. */
    private fun snappedTo(kind: QuickShapeKind): String = "Snapped to " + when (kind) {
        QuickShapeKind.LINE -> "a line"
        QuickShapeKind.POLYLINE -> "a polyline"
        QuickShapeKind.ARC -> "an arc"
        QuickShapeKind.CURVE -> "a curve"
        QuickShapeKind.ELLIPSE -> "an ellipse"
        QuickShapeKind.CIRCLE -> "a circle"
        QuickShapeKind.TRIANGLE -> "a triangle"
        QuickShapeKind.EQUILATERAL_TRIANGLE -> "an equilateral triangle"
        QuickShapeKind.QUADRILATERAL -> "a quadrilateral"
        QuickShapeKind.RECTANGLE -> "a rectangle"
        QuickShapeKind.SQUARE -> "a square"
    }

    /** The stroke held still snapped to a shape (the canvas's touches did it). */
    fun quickShapeSnapped() {
        val info = session?.quickshapeInfo() ?: return
        quickShape = info
        quickShapeEditing = false
        showDone(snappedTo(info.kind))
    }

    /** The snapped shape changed (dragged, or a finger down while it is held). */
    fun quickShapeChanged() {
        quickShape = session?.quickshapeInfo() ?: quickShape
    }

    /** Undo or redo stepped through the snapped shape: as it now is, if it is still there. */
    private fun followQuickShape() {
        quickShape = session?.quickshapeInfo()
        if (quickShape == null) quickShapeEditing = false
    }

    /** The snapped shape was let go of as it is (the canvas's touches did it). */
    fun quickShapeEnded() {
        quickShape = null
        quickShapeEditing = false
        refreshFlags()
    }

    /** The last stroke snaps to the shape it looks like, if nothing has been done since (a QuickShape trigger). */
    fun quickShapeLast() {
        val info = session?.quickshapeLast() ?: return
        quickShape = info
        quickShapeEditing = false
        showDone(snappedTo(info.kind))
        refreshFlags()
    }

    fun chooseQuickShape(kind: QuickShapeKind) {
        quickShape = session?.quickshapeChoose(kind) ?: quickShape
    }

    /** Keeps the snapped shape as drawn. */
    fun endQuickShape() {
        if (quickShape == null) return
        session?.quickshapeDone()
        quickShape = null
        quickShapeEditing = false
        refreshFlags()
    }

    /** A tool's key: whatever mode is open ends, keeping what it made, as for the tool's button. */
    private fun toolKey(tool: ToolKind) {
        switchModes(ModeButton.Tool)
        select(tool)
    }

    fun toolPressed(tool: ToolKind) {
        // leaving a mode for a tool keeps what it made, and only picks the tool
        if (!switchModes(ModeButton.Tool)) {
            select(tool)
            return
        }
        if (this.tool == tool) {
            toggle(Panel.BRUSHES)
        } else {
            select(tool)
            if (panel == Panel.BRUSHES) panel = Panel.NONE
        }
    }

    /**
     * A tool button held: that tool takes the brush the current one has (erasing with the painting
     * brush, say), and becomes the tool.
     */
    fun toolHeld(target: ToolKind) {
        val s = session ?: return
        val brush = currentBrush ?: return
        if (target == tool || !switchModes(ModeButton.ToolHeld)) return
        select(target)
        if (s.selectBrush(brush.set, brush.index)) {
            currentBrush = s.currentBrush()
            readSliders()
            brushSets = s.brushLibrary()
            keepChoices(s)
        }
        if (panel == Panel.BRUSHES) panel = Panel.NONE
        showDone(
            when (target) {
                ToolKind.PAINT -> "Painting"
                ToolKind.SMUDGE -> "Smudging"
                ToolKind.ERASE -> "Erasing"
            } + " with the current brush",
        )
    }

    fun showSet(index: Int) {
        shownSet = index
        pickedBrushes.clear()
        if (index == RECENT_SET) {
            readRecentBrushes()
            return
        }
        // the set's last chosen brush becomes the current one, as choosing it again would: the
        // brush it shows highlighted is the one that paints
        session?.brushSetChoice(index.toUInt())?.let { chooseBrush(it) }
    }

    // ---- time-lapse ----

    private var timeLapse: TimeLapse? = null
    var timeLapseRecording by mutableStateOf(true)
        private set

    /** The replay shows over everything. */
    var timeLapseReplaying by mutableStateOf(false)

    /** Something has been recorded (Replay and Export need it). */
    var timeLapseRecorded by mutableStateOf(false)
        private set

    /** Recording was turned off with something recorded: whether to delete it is asked. */
    var purgeAsking by mutableStateOf(false)
        private set

    /** Frames recorded, for the replay. */
    fun timeLapseFrames() = timeLapse?.count ?: 0

    fun timeLapseFrame(i: Int): Bitmap? = timeLapse?.frame(i)

    /** Whether frame [i] is kept: one that can't be read but is, this device can't decode. */
    fun timeLapseFrameKept(i: Int): Boolean = timeLapse?.kept(i) ?: false

    fun changeTimeLapseRecording(on: Boolean) {
        timeLapse?.recording = on
        timeLapseRecording = on
        // the switch goes off at once; then what was recorded may be deleted
        if (!on && timeLapseFrames() > 0) purgeAsking = true
    }

    /** The answer to [purgeAsking]: what was recorded deleted, or kept. */
    fun answerPurge(purge: Boolean) {
        purgeAsking = false
        if (purge) timeLapse?.purge()
        timeLapseRecorded = timeLapseFrames() > 0
    }

    private var frameJob: Job? = null
    private var frameStale = false

    /** Records the canvas as a time-lapse frame, one at a time while changes come. */
    private fun recordFrame() {
        val t = timeLapse ?: return
        if (!t.recording) return
        if (frameJob?.isActive == true) {
            frameStale = true
            return
        }
        val s = session ?: return
        frameJob = viewModelScope.launch {
            var asked = false
            do {
                frameStale = false
                // read back at the size frames are kept, private layers left out, and kept by the
                // core without the picture coming here: a frame after each stroke, taken by the
                // frame that lays it and kept off this thread (one the core fails to read is left
                // out, and goes in the log)
                withContext(Dispatchers.Default) {
                    try {
                        if (t.recordFrom(s)) asked = true
                    } catch (fault: io.github.artcraftandroid.procraft.core.InternalException) {
                        AppLog.e("timelapse", "a time-lapse frame failed in the core", fault)
                    }
                }
                // one that couldn't be kept (the storage full) is told once
                t.takeProblem()?.let { message = it }
            } while (frameStale)
            // (a frame asked for is kept a moment later)
            timeLapseRecorded = asked || t.count > 0
        }
    }

    /** A time-lapse video is being made: another isn't started over it (they'd share its file). */
    var timeLapseExporting by mutableStateOf(false)
        private set

    /** An export under way as its card shows it: how far it has come (0..1), and once [done]. */
    data class ExportShown(val progress: Float, val done: Boolean = false)

    /** The export card, while an export runs (null without one). */
    var exportShown by mutableStateOf<ExportShown?>(null)
        private set

    @Volatile
    private var exportCancelled = false

    /** The exports, one at a time, each apart from its card (see [ExportRunner]). */
    private val exports = ExportRunner(viewModelScope, { AppLog.i(TAG, it) })

    /** The stage an export made here (not by the core) is at, for the log. */
    @Volatile
    private var exportStage = ""

    /** The export card's Cancel: the card goes at once, the export stops, and nothing is shared. */
    fun cancelExport() {
        exportCancelled = true
        exports.cancel()
    }

    /**
     * The time-lapse as a video in the cache, to share: all of it, or [seconds] long; its card
     * shows how far it has come and a check once made. Null if it was cancelled or couldn't be
     * made (a notice says so).
     */
    suspend fun exportTimeLapse(seconds: Int?): File? {
        // (none of these goes by unsaid in the log)
        val t = timeLapse ?: return null.also { AppLog.w(TAG, "a time-lapse export asked with no time-lapse open") }
        val s = session ?: return null.also { AppLog.w(TAG, "a time-lapse export asked with no artwork open") }
        if (timeLapseExporting || exportShown != null) {
            AppLog.i(TAG, "a time-lapse export asked while another export runs: not begun")
            return null
        }
        if (exports.busy) {
            AppLog.i(TAG, "a time-lapse export asked while the one before still ends: not begun")
            showNotice(EXPORT_STILL_ENDING, warning = true)
            return null
        }
        timeLapseExporting = true
        exportCancelled = false
        exportStage = ""
        exportShown = ExportShown(0f)
        try {
            // (how far it has come, a step a hundredth, read by the card as the runner asks)
            var done = 0f
            val ended = exports.run(
                "time-lapse",
                progress = { done },
                stage = { exportStage },
                shown = { exportShown = ExportShown(it) },
                stop = { exportCancelled = true },
                discard = { it.delete() },
            ) {
                withContext(Dispatchers.IO) {
                    val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
                    val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), false)
                    val out = File(dir, "$base.mp4")
                    out.delete()
                    val ok = runCatching {
                        t.export(out, seconds) { now ->
                            done = (now * 100).toInt() / 100f
                            exportStage = "making the video (${(now * 100).toInt()}%)"
                            !exportCancelled
                        }
                    }.onFailure { AppLog.e(TAG, "exporting the time-lapse", it) }.getOrDefault(false)
                    // (a video cut short by Cancel, or none: never left behind)
                    if (!ok || exportCancelled) out.delete()
                    out.takeIf { ok && !exportCancelled }
                }
            } ?: return null
            when (ended) {
                is ExportRunner.Ended.Cancelled -> return null.also { AppLog.i(TAG, "the time-lapse export was cancelled at ${ended.stage.ifEmpty { "its start" }} after ${ended.ms} ms: its card went at once") }
                is ExportRunner.Ended.Stuck -> return null.also { showNotice(EXPORT_STUCK, warning = true) }
                else -> {}
            }
            if (exportCancelled) return null.also { (ended as? ExportRunner.Ended.Made)?.value?.delete() }
            val made = (ended as? ExportRunner.Ended.Made)?.value
            if (made == null) {
                // which of the three: they are different faults, in a report too
                val why = withContext(Dispatchers.IO) {
                    when {
                        t.frame(0)?.also { it.recycle() } != null -> "The time-lapse video couldn't be made."
                        t.kept(0) -> "The time-lapse can't be read on this device."
                        else -> TIME_LAPSE_MISSING
                    }
                }
                AppLog.w(TAG, "the time-lapse export told: $why")
                showNotice(why, warning = true)
                return null
            }
            // frames left in their place, not left out silently
            if (t.unread > 0) showNotice("${t.unread} frames of the time-lapse can't be read on this device: the one before each shows in its place.", warning = true)
            // a copy for the folder a plugin keeps them in, if one does
            plugins.videoExported(made.path, s.name())
            // full, then the check drawn in it before the card goes
            exportShown = ExportShown(1f, done = true)
            kotlinx.coroutines.delay(EXPORT_DONE_MS)
            return made
        } finally {
            exportShown = null
            timeLapseExporting = false
        }
    }

    // ---- crop and resize: the shared core edits it (crates/core crop_edit.rs); these show it ----

    /** The rectangle being kept (canvas pixels: left, top, width, height), or null outside crop. */
    var cropRect by mutableStateOf<androidx.compose.ui.geometry.Rect?>(null)
        private set
    var cropAngle by mutableStateOf(0f)
        private set
    var cropResample by mutableStateOf(false)
        private set
    /** With resampling, the size what is kept becomes. */
    var cropSize by mutableStateOf(0 to 0)
        private set
    var cropAspectLocked by mutableStateOf(false)
        private set
    var cropSettingsOpen by mutableStateOf(false)
    var cropSnapping by mutableStateOf(false)
        private set
    /** The canvas's dots per inch, as the crop's settings have it. */
    var cropDpi by mutableStateOf(132f)
        private set
    /** While a corner or side of the frame is dragged: the size it frames, by the touch. */
    var cropReadout by mutableStateOf<io.github.artcraftandroid.procraft.core.CropReadout?>(null)
        private set
    /**
     * While the frame is dragged with snapping on: the lines it lies on, across the canvas (x0, y0,
     * x1, y1 in turn, window pixels), each running on [cropSnapFade] window pixels past both ends.
     */
    var cropSnapLines by mutableStateOf<List<Float>>(emptyList())
        private set
    var cropSnapFade by mutableStateOf(0f)
        private set
    /** The window outside the frame (convex polygons, x and y in turn, window pixels), darkened by [cropVeilColour]. */
    var cropVeil by mutableStateOf<List<List<Float>>>(emptyList())
        private set
    var cropVeilColour by mutableStateOf(0)
        private set
    /** The frame where it reaches past the canvas (convex polygons), in the background's colour [cropSurroundColour]: the canvas as it would grow. */
    var cropSurround by mutableStateOf<List<List<Float>>>(emptyList())
        private set
    var cropSurroundColour by mutableStateOf(0)
        private set

    /** The crop as the core has it now. */
    private fun readCrop() {
        val c = session?.cropShown()
        cropRect = c?.let { androidx.compose.ui.geometry.Rect(it.x, it.y, it.x + it.width, it.y + it.height) }
        cropReadout = c?.readout
        cropSnapLines = c?.snapLines ?: emptyList()
        cropVeil = c?.veil ?: emptyList()
        cropSurround = c?.surround ?: emptyList()
        if (c == null) return
        cropVeilColour = c.veilColour.toInt()
        cropSurroundColour = c.surroundColour.toInt()
        cropSnapFade = c.snapFade
        cropAngle = c.angle
        cropResample = c.resample
        cropSize = c.sizeWidth.toInt() to c.sizeHeight.toInt()
        cropAspectLocked = c.aspectLocked
        cropSnapping = c.snapping
        cropDpi = c.dpi
    }

    fun changeCropDpi(dpi: Float) {
        session?.cropSetDpi(dpi)
        readCrop()
    }

    /** The canvas's size, pixels. */
    fun canvasSize(): Pair<Int, Int> = session?.info()?.let { it.width.toInt() to it.height.toInt() } ?: (0 to 0)

    fun beginCrop() = startCrop(reset = false)

    /** Reset: as Crop and Resize starts, but snapping stays as it is. */
    fun resetCrop() = startCrop(reset = true)

    private fun startCrop(reset: Boolean) {
        closePanels()
        val (w, _) = canvasSize()
        if (w == 0) return
        // the canvas fitted to the screen and shrunk, in the middle, so the frame's handles are clear
        if (reset) session?.cropReset() else session?.cropBegin()
        refreshView()
        followView()
        readCrop()
        cropSettingsOpen = false
    }

    /** The canvas's touches moved the crop's frame or let it go (they drag it; two fingers move the canvas with it). */
    fun cropTouched() = readCrop()

    /** The turn: the picture turns under the frame, which stays where it shows. */
    fun changeCropAngle(radians: Float) {
        session?.cropSetAngle(radians)
        refreshView()
    }

    fun changeCropResample(on: Boolean) {
        session?.cropSetResample(on)
        readCrop()
    }

    fun changeCropAspectLocked(on: Boolean) {
        session?.cropSetAspectLocked(on)
        readCrop()
    }

    fun changeCropSnapping(on: Boolean) {
        session?.cropSetSnapping(on)
        readCrop()
    }

    /** A width or height typed in: resampling, it is the new size; otherwise the kept rectangle's. */
    fun changeCropSize(width: Int?, height: Int?) {
        session?.cropSetSize(width?.coerceAtLeast(1)?.toUInt(), height?.coerceAtLeast(1)?.toUInt())
        readCrop()
    }

    fun endCrop(keep: Boolean) {
        if (cropRect == null) return
        cropRect = null
        cropSettingsOpen = false
        val s = session ?: return
        // either way the canvas is fitted to the screen again: cancelled, growing back into place
        val changed = s.cropEnd(keep)
        // a crop the GPU couldn't make: the canvas is as it was, and says so
        s.takeFailure()?.let { showNotice(it, warning = true) }
        if (!keep) {
            refreshView()
            followView()
            return
        }
        if (changed) {
            thumbnails.clear()
            thumbnailVersions.clear()
        }
        refresh()
        refreshView()
        if (changed && layersShown) refreshThumbnails()
    }

    // ---- the reference windows ----

    /** What a window shows. A face needs face tracking, which this app doesn't have yet, so an
     *  artwork saved showing one opens on the canvas, and Face isn't offered. */
    enum class ReferenceMode { CANVAS, IMAGE, MODEL }

    /**
     * A Reference window: the artwork's own ([index] 0, which Reference in the Canvas tab shows and
     * hides), or one opened besides it while a plugin lets more than one be open. Each is kept by
     * the core with the artwork: where it is, its size, what it shows and its imported picture.
     */
    inner class ReferenceWindow(val index: Int) {
        var on by mutableStateOf(false)
            private set
        var mode by mutableStateOf(ReferenceMode.CANVAS)
            private set

        /** The whole canvas as it is, kept up to date while the window shows it. */
        var canvas by mutableStateOf<ImageBitmap?>(null)
            private set

        /** [canvas] is the canvas at its own size (not made smaller): its pixels are the canvas's. */
        var canvasWhole by mutableStateOf(false)
            private set
        /** The picture imported into it, held while the window shows: a hidden window holds none. */
        var image by mutableStateOf<ImageBitmap?>(null)
            private set

        /** The picture imported is being read from the artwork, to show. */
        var readingPicture by mutableStateOf(false)
            private set
        private var pictureJob: Job? = null

        /** How the window shows the canvas and a picture imported, each zoomed and moved by two fingers on its own. */
        var canvasView by mutableStateOf(io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f))
            private set
        var imageView by mutableStateOf(io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f))
            private set

        /** Where the window is (window pixels), and the size of its picture. */
        var offset by mutableStateOf(Offset.Unspecified)
            private set

        /** The window's bars are slid out of the way. */
        var barsHidden by mutableStateOf(false)
            private set
        var size by mutableStateOf(DpSize(REFERENCE_WIDTH_DP.dp, REFERENCE_HEIGHT_DP.dp))
            private set

        /** Its picture's size until it is sized: 350 wide, the whole window the canvas's shape, so the canvas fills it (the core's). */
        private var first = DpSize(REFERENCE_WIDTH_DP.dp, REFERENCE_HEIGHT_DP.dp)

        /** The screen the window was last laid out on (pixels), and its bars' height together (pixels). */
        private var room by mutableStateOf(androidx.compose.ui.geometry.Size.Unspecified)
        private var bars = 0f

        /**
         * The window's picture as it shows: as big as it was sized, within the window's least and most
         * (the core's), and no bigger than the screen.
         */
        val shown: DpSize get() = fitted(size)

        private fun fitted(size: DpSize): DpSize {
            val room = room
            val (w, h) = if (room.isSpecified) room.width / density to room.height / density else Float.NaN to Float.NaN
            val s = io.github.artcraftandroid.procraft.core.referenceWindowSize(size.width.value, size.height.value, w, h)
            return DpSize(s.width.dp, s.height.dp)
        }

        /** Where the window at [at] (pixels) goes to be all on the screen it was last laid out on (its top left, if it is bigger). */
        private fun onScreen(at: Offset): Offset {
            val room = room
            if (!room.isSpecified) return at
            val shown = shown
            val p = io.github.artcraftandroid.procraft.core.referenceWindowFitted(
                at.x, at.y, shown.width.value * density, shown.height.value * density + bars, room.width, room.height,
            )
            return Offset(p.x, p.y)
        }

        private var job: Job? = null
        private var stale = false

        /** The window as the artwork [s] left it, or none if it never had one. */
        fun restore(s: CanvasSession) {
            val canvas = s.info()
            val f = io.github.artcraftandroid.procraft.core.referenceWindowFirstSize(canvas.width, canvas.height)
            first = DpSize(f.width.dp, f.height.dp)
            forget()
            val w = s.referenceWindowAt(index.toUInt()) ?: return
            mode = when (w.shows) {
                io.github.artcraftandroid.procraft.core.ReferenceShows.IMAGE -> ReferenceMode.IMAGE
                io.github.artcraftandroid.procraft.core.ReferenceShows.CANVAS,
                io.github.artcraftandroid.procraft.core.ReferenceShows.FACE -> ReferenceMode.CANVAS
                io.github.artcraftandroid.procraft.core.ReferenceShows.MODEL -> ReferenceMode.MODEL
            }
            if (w.sized) size = DpSize(w.width.dp, w.height.dp)
            if (w.placed) offset = Offset(w.x * density, w.y * density)
            canvasView = w.canvasView
            imageView = w.imageView
            on = w.shown
            readPicture(s)
            refresh()
        }

        /** The picture imported into it read from the artwork [s], while the window shows and has none yet. */
        private fun readPicture(s: CanvasSession) {
            if (!on || image != null || pictureJob?.isActive == true) return
            readingPicture = true
            pictureJob = viewModelScope.launch {
                val picture = withContext(Dispatchers.IO) {
                    runCatching {
                        s.referencePictureAt(index.toUInt())?.let { png -> windowPicture { o -> BitmapFactory.decodeByteArray(png, 0, png.size, o) } }
                    }.getOrNull()
                }
                if (picture != null && session === s && on) image = picture.asImageBitmap()
                readingPicture = false
            }
        }

        /** The picture being read from the artwork no longer wanted. */
        private fun stopReading() {
            pictureJob?.cancel()
            readingPicture = false
        }

        /** The window has gone from the screen (faded out): a hidden one holds no picture, and reads it again as it shows. */
        fun gone() {
            if (on) return
            stopReading()
            image = null
        }

        /** No artwork is open: the window belongs to the canvas, so nothing of it stays for the gallery or the next artwork. */
        fun forget() {
            job?.cancel()
            stopReading()
            stale = false
            on = false
            mode = ReferenceMode.CANVAS
            canvas = null
            canvasWhole = false
            image = null
            canvasView = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f)
            imageView = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f)
            offset = Offset.Unspecified
            barsHidden = false
            size = first
        }

        /** The window as it now is, for the core. */
        fun state(): io.github.artcraftandroid.procraft.core.ReferenceWindowState {
            val placed = offset != Offset.Unspecified
            return io.github.artcraftandroid.procraft.core.ReferenceWindowState(
                shown = on,
                shows = when (mode) {
                    ReferenceMode.CANVAS -> io.github.artcraftandroid.procraft.core.ReferenceShows.CANVAS
                    ReferenceMode.IMAGE -> io.github.artcraftandroid.procraft.core.ReferenceShows.IMAGE
                    ReferenceMode.MODEL -> io.github.artcraftandroid.procraft.core.ReferenceShows.MODEL
                },
                sized = size != first,
                width = size.width.value,
                height = size.height.value,
                placed = placed,
                x = if (placed) offset.x / density else 0f,
                y = if (placed) offset.y / density else 0f,
                canvasView = canvasView,
                imageView = imageView,
            )
        }

        /** The window as it now is, kept with the artwork. */
        private fun keep() {
            session?.setReferenceWindowAt(index.toUInt(), state())
        }

        fun changeOn(on: Boolean) {
            this.on = on
            keep()
            if (on) {
                session?.let(::readPicture)
                refresh()
            }
        }

        fun changeMode(mode: ReferenceMode) {
            this.mode = mode
            keep()
            refresh()
        }

        /**
         * The window laid out on a screen [width] × [height] (pixels), its bars [bars] (pixels) tall
         * together: the first time in the middle, in the lower half; then where it was put, all of it on
         * the screen (an artwork may have left it on a screen of another shape, or the screen changed:
         * turned, or split). What the artwork keeps changes only as the window is moved or sized.
         */
        fun place(width: Float, height: Float, bars: Float) {
            val room = androidx.compose.ui.geometry.Size(width, height)
            if (this.room != room) this.room = room
            this.bars = bars
            if (offset == Offset.Unspecified) {
                val shown = shown
                val tall = shown.height.value * density + bars
                offset = Offset((width - shown.width.value * density) / 2f, minOf(height - REFERENCE_TOP_DP * density, height - tall).coerceAtLeast(0f))
                return
            }
            val at = onScreen(offset)
            if (at != offset) offset = at
        }

        fun move(by: Offset) {
            offset = onScreen(offset + by)
            keep()
        }

        /** Moved by its grab line with the snapping the plugins give the panels (the artwork's own window alone). */
        private var held = false

        /** Its grab line pressed: while a plugin snaps the panels, the artwork's own window moves snapping from here. */
        fun hold() {
            held = index == 0 && layoutLook.on && layoutLook.snap > 0f &&
                panelLayout.hold(io.github.artcraftandroid.procraft.core.LayoutPiece.REFERENCE, false, 0f, 0f)
        }

        /** Dragged by its grab line, [total] all told since it was pressed, [by] since last (window pixels). */
        fun drag(total: Offset, by: Offset) {
            val shown = if (held) panelLayout.drag(total.x / density, total.y / density) else null
            if (shown == null) {
                move(by)
                return
            }
            offset = onScreen(Offset(shown.x * density, shown.y * density))
            keep()
        }

        /** Its grab line let go. */
        fun letGo() {
            if (!held) return
            held = false
            panelLayout.letGo()
            layoutChanged()
        }

        /** A drag on a size handle, from the size the window shows at; from the left one the window's left edge moves. */
        fun resize(dx: Dp, dy: Dp, fromLeft: Boolean) {
            val old = shown
            val new = fitted(DpSize(old.width + if (fromLeft) -dx else dx, old.height + dy))
            if (fromLeft) offset = offset.copy(x = offset.x + (old.width - new.width).value * density)
            size = new
            offset = onScreen(offset)
            keep()
            sharpen()
        }

        fun importPicture(uri: android.net.Uri) {
            val s = session
            viewModelScope.launch {
                val image = withContext(Dispatchers.IO) {
                    runCatching {
                        val resolver = getApplication<Application>().contentResolver
                        // no bigger than the core keeps it
                        windowPicture { o -> resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, o) } }
                    }.getOrNull()
                }
                if (image == null) {
                    message = "This picture can't be opened."
                } else if (s != null && session === s) {
                    stopReading()
                    this@ReferenceWindow.image = image.asImageBitmap()
                    imageView = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f)
                    keep()
                    // kept with the artwork as a PNG, whatever kind of file it came from
                    withContext(Dispatchers.IO) {
                        val png = java.io.ByteArrayOutputStream()
                        if (image.compress(Bitmap.CompressFormat.PNG, 100, png)) s.setReferencePictureAt(index.toUInt(), png.toByteArray())
                    }
                }
            }
        }

        /** A tap on the window's picture: its bars slide away, or back. */
        fun toggleBars() {
            barsHidden = !barsHidden
        }

        /** Two taps on the window's picture: it fits the window again, the bars out of the way. */
        fun fit() {
            val fitted = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f)
            if (mode == ReferenceMode.IMAGE) imageView = fitted else canvasView = fitted
            barsHidden = true
            keep()
        }

        fun clear() {
            stopReading()
            image = null
            imageView = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f)
            session?.clearReferencePictureAt(index.toUInt())
            keep()
        }

        /**
         * Two fingers on the window's picture ([sizes]) moved from [from] to [to] (their middle, pixels
         * in the picture's area), [spread] times as far apart: the picture zooms and moves with them.
         */
        fun pinch(sizes: io.github.artcraftandroid.procraft.core.ReferenceSizes, from: Offset, to: Offset, spread: Float) {
            val image = mode == ReferenceMode.IMAGE
            val view = if (image) imageView else canvasView
            // the model turns under the finger, and doesn't move in the window
            if (mode == ReferenceMode.MODEL) {
                session?.referenceModelTurn(to.x - from.x, to.y - from.y, sizes.windowWidth)
                refresh()
                return
            }
            val next = io.github.artcraftandroid.procraft.core.referenceViewPinched(view, sizes, from.x, from.y, to.x, to.y, spread)
            if (image) imageView = next else canvasView = next
            keep()
            sharpen()
        }

        /** The side the canvas was last read at for the window (0: not yet). */
        private var readSide = 0

        /**
         * The side to read the canvas at for the window as it shows now: a pixel of it for each
         * pixel of the screen it covers, zoomed as it is (the core's reference_canvas_side).
         */
        private fun canvasSide(s: CanvasSession): Int {
            val shown = shown
            val info = s.info()
            return io.github.artcraftandroid.procraft.core.referenceCanvasSide(
                shown.width.value * density, shown.height.value * density + bars, canvasView.zoom, info.width, info.height,
            ).toInt()
        }

        /** The canvas read again when the window, zoomed or sized, shows it at another size than it was read at. */
        private fun sharpen() {
            val s = session ?: return
            if (on && mode == ReferenceMode.CANVAS && readSide != 0 && canvasSide(s) != readSide) refresh()
        }

        /** Reads the canvas again for the window, at most every so often while changes come. */
        fun refresh() {
            if (!on || (mode != ReferenceMode.CANVAS && mode != ReferenceMode.MODEL)) return
            if (job?.isActive == true) {
                stale = true
                return
            }
            val s = session ?: return
            job = viewModelScope.launch {
                do {
                    stale = false
                    val model = mode == ReferenceMode.MODEL
                    // as sharp as the window shows it, zoomed as it is (not a few hundred pixels blown up)
                    val side = if (model) MODEL_REFERENCE_PIXELS else canvasSide(s)
                    val made = withContext(Dispatchers.Default) {
                        val t = (if (model) s.referenceModelPicture(side.toUInt()) else s.referenceCanvas(side.toUInt()))
                            ?: return@withContext null
                        val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                        bitmap.asImageBitmap() to (t.width == s.info().width)
                    }
                    if (made != null && session === s) {
                        canvas = made.first
                        canvasWhole = made.second
                        if (!model) readSide = side
                    }
                    kotlinx.coroutines.delay(REFERENCE_INTERVAL_MS)
                } while (stale)
            }
        }
    }

    /** The artwork's Reference windows: its own first, then those opened besides it. */
    val referenceWindows = androidx.compose.runtime.mutableStateListOf(ReferenceWindow(0))

    /** Whether the artwork's own window shows (Reference in the Canvas tab). */
    val referenceOn: Boolean get() = referenceWindows.firstOrNull()?.on == true

    fun changeReferenceOn(on: Boolean) {
        referenceWindows.firstOrNull()?.changeOn(on)
    }

    /**
     * The windows as the artwork [s] left them. Each artwork has its own, kept by the core with the
     * artwork: they stay with it through a close or the process ending.
     */
    private fun restoreReference(s: CanvasSession) {
        forgetReference()
        referenceWindows.firstOrNull()?.restore(s)
        for (i in 1 until s.referenceWindowCount().toInt()) referenceWindows.add(ReferenceWindow(i).also { it.restore(s) })
    }

    /** No artwork is open: the windows belong to the canvas, so nothing of them stays for the gallery or the next artwork. */
    private fun forgetReference() {
        referenceWindows.forEach { it.forget() }
        referenceWindows.removeAll { it.index > 0 }
    }

    /** Another window opened besides those open, a little down and right of [from], showing the canvas. */
    fun addReferenceWindow(from: ReferenceWindow) {
        val s = session ?: return
        if (referenceWindows.size >= referenceWindowsAllowed) return
        val step = REFERENCE_STEP_DP
        val placed = from.offset != Offset.Unspecified
        val state = from.state().copy(
            shown = true,
            shows = io.github.artcraftandroid.procraft.core.ReferenceShows.CANVAS,
            placed = placed,
            x = if (placed) from.offset.x / density + step else 0f,
            y = if (placed) from.offset.y / density + step else 0f,
            canvasView = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f),
            imageView = io.github.artcraftandroid.procraft.core.ReferenceView(1f, 0f, 0f),
        )
        val index = s.addReferenceWindow(state)?.toInt() ?: return
        referenceWindows.add(ReferenceWindow(index).also { it.restore(s) })
    }

    /** [w] closed: the artwork's own hides; one opened besides it goes, with its picture. */
    fun closeReferenceWindow(w: ReferenceWindow) {
        if (w.index == 0) {
            w.changeOn(false)
            return
        }
        val s = session ?: return
        s.removeReferenceWindow(w.index.toUInt())
        // those after it each take the index before theirs: read again as the artwork has them
        referenceWindows.filter { it.index > 0 }.forEach { it.forget() }
        referenceWindows.removeAll { it.index > 0 }
        for (i in 1 until s.referenceWindowCount().toInt()) referenceWindows.add(ReferenceWindow(i).also { it.restore(s) })
    }

    /**
     * The eyedropper over a window's [picture] at its point ([px], [py]) (a window pixel spanning
     * [per] of its pixels), the finger (or the [pen]) at window point [at]: the colour there and what is around it.
     */
    fun pickReference(picture: ImageBitmap, px: Float, py: Float, per: Float, at: Offset, pen: Boolean = false) {
        val bitmap = picture.asAndroidBitmap()
        val x = px.toInt().coerceIn(0, bitmap.width - 1)
        val y = py.toInt().coerceIn(0, bitmap.height - 1)
        val rgb = bitmap.getPixel(x, y) and 0xFFFFFF
        // as much of the picture as the loupe's window shows, around the point
        val n = (PICK_WINDOW_DP * density * per).roundToInt().coerceIn(1, minOf(bitmap.width, bitmap.height))
        val around = Bitmap.createBitmap(bitmap, (x - n / 2).coerceIn(0, bitmap.width - n), (y - n / 2).coerceIn(0, bitmap.height - n), n, n)
        picking = PickState(at.x, at.y, around.asImageBitmap(), rgb, fromReference = true, lift = loupeLift(pen))
    }

    /** Reads the canvas again for the windows that show it. */
    fun refreshReference() {
        referenceWindows.forEach { it.refresh() }
    }

    // ---- text ----

    /** The text being edited, as it stands; null when no text is being edited. */
    var textInfo by mutableStateOf<TextInfo?>(null)
        private set

    /** What the hidden text field holds: the text with its caret and selection. */
    var textField by mutableStateOf(TextFieldValue(""))
        private set

    /** The style sheet (fonts, styles, design, attributes) is open over the keyboard. */
    var textStyleOpen by mutableStateOf(false)

    /**
     * The look the style sheet shows for the letters chosen (the first one's; underline and outline
     * on only when all of them have it), or for what is typed next at the caret.
     */
    var textLook by mutableStateOf<TextRunInfo?>(null)
        private set

    /** The letters chosen in the text field as the core counts them (not UTF-16): first and last. */
    private fun textChosen(v: TextFieldValue = textField): Pair<UInt, UInt> =
        textIndexFromUtf16(v.text, v.selection.min.toUInt()) to textIndexFromUtf16(v.text, v.selection.max.toUInt())

    private fun refreshTextLook() {
        val (start, end) = textChosen()
        textLook = session?.textLook(start, end)
    }

    /**
     * The look of the letters chosen changed by [change] (theirs alone); with only a caret, the look
     * of what is typed there next.
     */
    fun restyleText(change: TextStyleChange) {
        val (start, end) = textChosen()
        val now = session?.textRestyle(start, end, change) ?: return
        textInfo = now
        renderText()
        refreshTextLook()
    }

    /** The text as it was when the style sheet opened, for its Cancel. */
    private var textBeforeStyle: TextInfo? = null

    /** The canvas's dots per inch. */
    fun canvasDpi(): Float = session?.info()?.dpi?.takeIf { it.isFinite() }?.coerceAtLeast(1f) ?: 132f

    fun openTextStyle() {
        textBeforeStyle = textInfo
        textStyleOpen = true
    }

    /** The style sheet's Cancel: its changes go back (the text, where it is and its width stay), and the keyboard returns. */
    fun cancelTextStyle() {
        textBeforeStyle?.let { before -> changeText { before.copy(text = it.text, x = it.x, y = it.y, width = it.width) } }
        textStyleOpen = false
    }

    private val systemClipboard get() = getApplication<Application>().getSystemService(android.content.ClipboardManager::class.java)

    /** Copies the selected text (all of it if none is), and with [cut] takes it out. */
    fun copyText(cut: Boolean) {
        val v = textField
        val sel = if (v.selection.collapsed) TextRange(0, v.text.length) else v.selection
        val part = v.text.substring(sel.min, sel.max)
        if (part.isEmpty()) return
        // a system clipboard that refuses it: the words stay where they are, cut or not
        if (runCatching { systemClipboard?.setPrimaryClip(android.content.ClipData.newPlainText("Text", part)) }.isFailure) {
            showNotice("The system clipboard didn't take the text.", warning = true)
            return
        }
        if (cut) changeTextField(TextFieldValue(v.text.removeRange(sel.min, sel.max), TextRange(sel.min)))
    }

    /** Puts the copied text in place of the selection. */
    fun pasteText() {
        val add = runCatching { systemClipboard?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(getApplication())?.toString() }.getOrNull() ?: return
        val v = textField
        val text = v.text.replaceRange(v.selection.min, v.selection.max, add)
        changeTextField(TextFieldValue(text, TextRange(v.selection.min + add.length)))
    }

    /** Copies a font file into the app and offers it (the core keeps it); the text being edited takes it. */
    fun importFonts(uris: List<android.net.Uri>) {
        viewModelScope.launch {
            val families = withContext(Dispatchers.IO) { uris.mapNotNull { importFont(it) } }
            val family = families.firstOrNull() ?: return@launch
            restyleText(TextStyleChange.Font(family))
            showDone(if (families.size > 1) "Fonts imported" else "Font imported")
        }
    }

    /** The font file at [uri] kept and offered: its family, or null. */
    private fun importFont(uri: android.net.Uri): String? =
        runCatching {
            val resolver = getApplication<Application>().contentResolver
            val name = resolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            } ?: "Font.ttf"
            val bytes = resolver.openInputStream(uri)?.use { it.readBytes() } ?: return@runCatching null
            // kept in the fonts folder by the core; a file that isn't a font is dropped
            TextRenderer.importFont(bytes, name)
        }.getOrNull()

    /** A stroke landed on a text layer: offer to rasterize it. */
    var askRasterize by mutableStateOf(false)

    private var textJob: Job? = null
    private var textGeneration = 0

    /** New text in the middle of the canvas, all of it selected for typing over. */
    fun addText() {
        val s = session ?: return
        closePanels()
        val rgb = colorRgb()
        // a medium sans, sized and placed as new text looks on screen (above the keyboard, about
        // a quarter of the way down)
        var info = TextInfo(
            text = "Text", font = "sans-serif", style = TextRenderer.medium.name,
            size = 0f,
            kerning = 0f, tracking = 0f, leading = 0f, baseline = 0f, opacity = 1f,
            align = TextAlignment.CENTER, underline = false, outline = false, vertical = false, allCaps = false,
            r = ((rgb shr 16) and 255) / 255f, g = ((rgb shr 8) and 255) / 255f, b = (rgb and 255) / 255f,
            x = 0f, y = 0f, width = 0f, runs = emptyList(),
        )
        info = s.newTextPlaced(info, windowSize.x, windowSize.y, screenDensity)
        if (s.textBegin(null, info) == null) {
            message = noRoom()
            return
        }
        startText(info)
    }

    /** Edits a text layer's text again. */
    fun editText(l: LayerInfo) = editTextOf(l.id)

    private fun editTextOf(id: ULong) {
        val s = session ?: return
        val info = s.layerText(id) ?: return
        closePanels()
        s.textBegin(id, info) ?: return
        startText(info)
    }

    /**
     * A stroke or tap on a text layer lifted (the shared core decides what it touched): on text, [edit] is that
     * text's layer, made current if it isn't, and its text is edited; elsewhere it asks to rasterize the current
     * layer, or a locked or hidden one says why it takes nothing.
     */
    fun textTouched(edit: ULong?) {
        if (edit == null) {
            if (currentTakesChanges(paint = true)) askRasterize = true
            return
        }
        if (layers.firstOrNull { it.current }?.id != edit) selectLayer(edit)
        editTextOf(edit)
    }

    /** Text layer [id] back in its box, selected but with the keyboard away (undo and redo of it). */
    private fun resumeText(id: ULong): Boolean {
        val s = session ?: return false
        val info = s.layerText(id) ?: return false
        s.textBegin(id, info) ?: return false
        startText(info, keyboard = false)
        return true
    }

    /** Whether the keyboard is wanted for the text being edited (a touch on the text asks for it). */
    var textKeyboard by mutableStateOf(true)

    private fun startText(info: TextInfo, keyboard: Boolean = true) {
        textKeyboard = keyboard
        textInfo = info
        textField = TextFieldValue(info.text, TextRange(0, info.text.length))
        textStyleOpen = false
        refreshTextLook()
        renderText()
        refresh()
    }

    /**
     * Letters chosen by [taps] quick taps in a row at window point [at] on the text being edited:
     * one puts the caret at the place nearest it, two choose the word there, three all of it. The
     * field's too, so what is typed goes there.
     */
    fun tapText(at: Offset, taps: Int) {
        val p = windowToCanvas(at) ?: return
        val chosen = session?.textTap(p.x, p.y, taps.coerceAtLeast(1).toUInt()) ?: return
        val text = textField.text
        val (start, end) = chosen.map { textIndexToUtf16(text, it).toInt() }.takeIf { it.size == 2 } ?: return
        changeTextField(TextFieldValue(text, TextRange(start, end)))
    }

    fun changeTextField(v: TextFieldValue) {
        val before = textField
        textField = v
        // what was typed is found against where the letters chosen were; then where they now are
        if (v.text != textInfo?.text) changeText { it.copy(text = v.text) }
        if (v.text != before.text || v.selection != before.selection) {
            val (start, end) = textChosen(v)
            session?.textSelect(start, end)
            refreshTextLook()
        }
    }

    fun changeText(f: (TextInfo) -> TextInfo) {
        val info = textInfo?.let(f) ?: return
        textInfo = session?.setText(info) ?: info
        renderText()
    }

    /**
     * Draws the text into its layer off the main thread (only where it was and now reaches), one
     * drawing at a time: those asked for while one draws are passed over for the latest.
     */
    private fun renderText() {
        val s = session ?: return
        if (textInfo == null) return
        val generation = ++textGeneration
        val before = textJob
        textJob = viewModelScope.launch {
            before?.join()
            if (generation == textGeneration) withContext(Dispatchers.Default) { TextRenderer.drawInto(s) }
        }
    }

    /** Ends editing text: [keep] makes it one undo step, otherwise it goes back. */
    fun endText(keep: Boolean) {
        val s = session ?: return
        if (textInfo == null) return
        val job = textJob
        textInfo = null
        textStyleOpen = false
        viewModelScope.launch {
            // the last drawing lands first
            job?.join()
            s.textEnd(keep)
            refresh()
            if (layersShown) refreshThumbnails()
        }
    }

    /** Moves the text being edited by a drag from window point [from] to [to]. */
    fun moveText(from: Offset, to: Offset) {
        val a = windowToCanvas(from) ?: return
        val b = windowToCanvas(to) ?: return
        changeText { it.copy(x = it.x + b.x - a.x, y = it.y + b.y - a.y) }
    }

    /** The side of the text box whose dot is within [reach] pixels of window point [p], if any. */
    fun textSideAt(p: Offset, reach: Float): TextSide? = session?.textSideAt(p.x, p.y, reach)

    /** A drag of the text box's [side] begins at window point [from]: the side follows it, the other staying put. */
    fun beginTextSide(side: TextSide, from: Offset): Boolean = session?.textSideBegin(side, from.x, from.y) == true

    /** The side being dragged follows the drag to window point [to]: the text wraps to the box's new width. */
    fun dragTextSide(to: Offset) {
        val info = session?.textSideDrag(to.x, to.y) ?: return
        textInfo = info
        renderText()
    }

    /** The side's drag ends: one undo step while the text is edited. */
    fun endTextSide() {
        session?.textSideEnd()
        refresh()
    }

    /**
     * Inside editing text, a change to its box's width undone ([undo]) or redone, the text still
     * edited; false if there is none.
     */
    private fun stepTextBox(undo: Boolean): Boolean {
        val s = session ?: return false
        val name = (if (undo) s.textBoxUndo() else s.textBoxRedo()) ?: return false
        s.editingText()?.let(s::layerText)?.let { textInfo = it }
        renderText()
        s.stepNotice(undo, name)?.let { showNotice(it) }
        refresh()
        return true
    }

    /** Whether the current layer holds editable text. */
    fun currentIsText() = layers.firstOrNull { it.current }?.text == true

    /** Why the current layer turned a change away. */
    enum class Blocked { LOCKED, HIDDEN, EMPTY_GROUP, MESH_HIDDEN, MESH_LOCKED, GROUP_HIDDEN, GROUP, SEVERAL, ALPHA_LOCKED }

    /** The current layer turned a change away, and why: a dialog offers to unlock or show it, or open Layers. */
    var blocked by mutableStateOf<Pair<Blocked, LayerInfo>?>(null)
        private set

    /** What hides the current layer, while [blocked] says it is hidden. */
    var blockedBy by mutableStateOf<io.github.artcraftandroid.procraft.core.HiddenBy?>(null)
        private set

    /**
     * Whether the current layer takes a change (a stroke, a transform, an adjustment, clearing,
     * cutting); if not (locked, hidden, or an empty group), a dialog says why. What was tried is
     * not done afterwards. With [paint] (a stroke or a fill) a group current says so too; an
     * adjustment or a [copy] (or a cut, [cut]) takes one layer, so a group current or several
     * layers chosen say so.
     */
    fun currentTakesChanges(paint: Boolean = false, adjustment: Adjustment? = null, copy: Boolean = false, cut: Boolean = false): Boolean {
        val current = layers.firstOrNull { it.current } ?: return true
        // the shared core decides
        val asked = when {
            paint -> session?.whyUnpainted()
            adjustment != null -> session?.whyNotAdjusted(adjustment)
            copy || cut -> session?.whyNotCopied(cut)
            else -> session?.whyBlocked()
        }
        // Liquify's alert is about the layer chosen whose alpha is locked
        val l = if (asked == io.github.artcraftandroid.procraft.core.Blocked.ALPHA_LOCKED) {
            session?.alphaLockedChosen()?.let { id -> layers.firstOrNull { it.id == id } } ?: current
        } else {
            current
        }
        val why = when (asked) {
            io.github.artcraftandroid.procraft.core.Blocked.LOCKED -> Blocked.LOCKED
            io.github.artcraftandroid.procraft.core.Blocked.HIDDEN -> Blocked.HIDDEN
            io.github.artcraftandroid.procraft.core.Blocked.EMPTY_GROUP -> Blocked.EMPTY_GROUP
            io.github.artcraftandroid.procraft.core.Blocked.MESH_HIDDEN -> Blocked.MESH_HIDDEN
            io.github.artcraftandroid.procraft.core.Blocked.MESH_LOCKED -> Blocked.MESH_LOCKED
            io.github.artcraftandroid.procraft.core.Blocked.GROUP_HIDDEN -> Blocked.GROUP_HIDDEN
            io.github.artcraftandroid.procraft.core.Blocked.GROUP -> Blocked.GROUP
            io.github.artcraftandroid.procraft.core.Blocked.SEVERAL -> Blocked.SEVERAL
            io.github.artcraftandroid.procraft.core.Blocked.ALPHA_LOCKED -> Blocked.ALPHA_LOCKED
            null -> return true
        }
        blockedBy = session?.hiddenBy()
        blocked = why to l
        return false
    }

    /** The dialog's answer: unlock or show the layer ([fix]), open Layers ([openLayers]), or neither. */
    fun answerBlocked(fix: Boolean, openLayers: Boolean) {
        val (why, l) = blocked ?: return
        blocked = null
        if (fix) {
            when (why) {
                Blocked.LOCKED -> toggleLocked(l)
                Blocked.ALPHA_LOCKED -> if (l.alphaLock) toggleAlphaLock(l)
                // its own box ticked (what else hides it stays)
                Blocked.HIDDEN, Blocked.GROUP_HIDDEN -> {
                    var said: String? = null
                    layerChange { said = it.showLayer(l.id) }
                    said?.let { showDone(it) }
                }
                Blocked.EMPTY_GROUP, Blocked.GROUP, Blocked.SEVERAL -> Unit
                Blocked.MESH_HIDDEN, Blocked.MESH_LOCKED -> {
                    session?.freeMeantMeshes()
                    readMeshes()
                }
            }
        }
        if (openLayers && floatingWindow(io.github.artcraftandroid.procraft.core.FloatingPanel.LAYERS) == null) panel = Panel.LAYERS
    }

    fun rasterize(l: LayerInfo) {
        layerChange { it.rasterizeLayer(l.id) }
        showDone(if (l.text) "Text rasterized" else "Layer rasterized", warning = true)
    }

    /**
     * A plugin's layer [l]: the strokes the selection takes (every one with nothing selected) given
     * the paint colour ([colour]), or the paint brush with its size and opacity, as strokes.
     */
    fun restyleStrokes(l: LayerInfo, colour: Boolean) = layerChange {
        it.selectLayer(l.id)
        it.restylePluginItems(colour, !colour, !colour, !colour)
    }

    // editing the library

    /** The set whose name is being edited in place. */
    var renamingSet by mutableStateOf<Int?>(null)

    /** The studio is open on a brush just made: cancelling throws it away. */
    private var studioNew = false

    /**
     * After a change to the library: read it again, keep it, and draw previews again (they go by place); or, with the
     * core's [moved] places of a drop, keep each sample stroke with its brush (a copy its original's), drawing none again.
     */
    private fun libraryChanged(moved: List<io.github.artcraftandroid.procraft.core.BrushPlaceChange>? = null) {
        val s = session ?: return
        // the strokes going with their brushes, taken before they are let go
        val key = { p: io.github.artcraftandroid.procraft.core.BrushPlace -> "${p.set}-${p.index}" }
        val kept = moved?.let { changes ->
            previewsAfterDrop(previewOrder.toList(), changes.map { key(it.was) to key(it.now) }).mapNotNull { (was, now) ->
                previews[was]?.let { Triple(now, it, shadedNames[was] == true) to previewLooks[was] }
            }
        }
        // picks go by place, which may hold another brush now, and so do sample strokes being drawn
        pickedBrushes.clear()
        previewRound++
        brushSets = s.brushLibrary()
        readLibraries()
        currentBrush = s.currentBrush()
        if (shownSet != RECENT_SET) shownSet = shownSet.coerceIn(0, (brushSets.size - 1).coerceAtLeast(0))
        recentBrushes = s.recentBrushes()
        readSliders()
        letGoOfPreviews()
        kept?.forEach { (made, look) -> keepPreview(made.first, made.second, made.third, look) }
        keepBrushLibrary(s)
    }

    fun duplicateBrush(b: BrushInfo) {
        session?.duplicateBrush(b.set, b.index) ?: return
        libraryChanged()
    }

    fun deleteBrush(b: BrushInfo) {
        if (session?.deleteBrush(b.set, b.index) == true) libraryChanged()
    }

    /** The places in set [set] of the brushes that came with the app and are changed: their library rows offer Reset. */
    fun resettableBrushes(set: Int): Set<UInt> = session?.resettableBrushes(set.toUInt())?.toSet() ?: emptySet()

    /** A changed brush that came with the app back to how it came (its name kept); a tool using it paints so. */
    fun resetBrush(b: BrushInfo) {
        if (session?.resetBrush(b.set, b.index) != true) return
        libraryChanged()
        readSliders()
    }

    /** The brush whose name is being edited in place, from its menu (its place, "set-index"). */
    var renamingBrush by mutableStateOf<String?>(null)

    fun renameBrush(b: BrushInfo, name: String) {
        renamingBrush = null
        if (session?.renameBrush(b.set, b.index, name) == true) libraryChanged()
    }

    /** The brushes of the shown set picked by a swipe right, by place ("set-index"). */
    val pickedBrushes = androidx.compose.runtime.mutableStateListOf<String>()

    fun togglePickedBrush(b: BrushInfo) {
        val key = "${b.set}-${b.index}"
        if (!pickedBrushes.remove(key)) pickedBrushes.add(key)
    }

    /** One brush is picked, in the current brush's set (which counts as picked): two, so Combine shows. */
    val canCombinePicked: Boolean
        get() {
            val c = currentBrush ?: return false
            val (set, _) = pickedBrushes.singleOrNull()?.let(::pickedPlace) ?: return false
            return set == c.set
        }

    private fun pickedPlace(key: String): Pair<UInt, UInt>? {
        val (set, index) = key.split('-').map { it.toUIntOrNull() ?: return null }
        return set to index
    }

    /** The picked brush becomes the current brush's second; a tool on either has the pair. Either a pair already, or one the app comes with: said so, nothing done. */
    fun combinePicked() {
        val s = session ?: return
        val c = currentBrush ?: return
        val (_, index) = pickedBrushes.singleOrNull()?.let(::pickedPlace) ?: return
        s.combineRefusal(c.set, c.index, index)?.let {
            showNotice(it)
            return
        }
        pickedBrushes.clear()
        if (s.combineBrushes(c.set, c.index, index)) {
            currentBrush = s.currentBrush()
            libraryChanged()
        }
    }

    fun deletePickedBrushes() {
        val s = session ?: return
        // from the last up, so the places of the rest hold
        val places = pickedBrushes.mapNotNull(::pickedPlace).sortedByDescending { it.second }
        pickedBrushes.clear()
        if (places.count { (set, index) -> s.deleteBrush(set, index) } > 0) libraryChanged()
    }

    /**
     * [brushes] (of one set, dragged together, in their order) let go [over] a set's row, a brush of
     * the set shown (its upper or lower half) or its list: along their own set they move there; onto
     * another set they are copied there, those dragged staying where they were (the core's
     * `brushDropPlace` says where).
     */
    fun dropBrushesOver(brushes: List<BrushInfo>, over: io.github.artcraftandroid.procraft.core.BrushDropOver) {
        val s = session ?: return
        val first = brushes.firstOrNull() ?: return
        val indices = brushes.filter { it.set == first.set }.map { it.index }
        // the sample strokes held go with their brushes, none drawn again (the rows would show blank meanwhile)
        val kept = previews.keys.mapNotNull(::pickedPlace).map { (set, index) -> io.github.artcraftandroid.procraft.core.BrushPlace(set, index) }
        libraryChanged(s.dropBrushesOverKeeping(first.set, indices, over, kept) ?: return)
    }

    /** A new brush at the top of the shown set, opened in the studio. */
    fun newBrush() {
        val s = session ?: return
        if (shownSet == RECENT_SET) shownSet = currentBrush?.set?.toInt() ?: 0
        s.newBrush(shownSet.toUInt()) ?: return
        libraryChanged()
        studioNew = true
        openStudio()
    }

    /** Every brush library, the one in use among them: for the libraries' cards and the title. */
    var brushLibraries by mutableStateOf<List<io.github.artcraftandroid.procraft.core.BrushLibraryInfo>>(emptyList())
        private set

    /** The library popover shows every library's card rather than the one in use. */
    var showingLibraries by mutableStateOf(false)

    /** The library whose name is being edited (its place), if one is. */
    var renamingLibrary by mutableStateOf<Int?>(null)

    /** The library to delete (its place), once that is confirmed. */
    var deletingLibrary by mutableStateOf<Int?>(null)

    /** The library in use's name, and its place. */
    val libraryName: String get() = brushLibraries.firstOrNull { it.current }?.name ?: "Brush library"
    val libraryPlace: Int get() = brushLibraries.indexOfFirst { it.current }.coerceAtLeast(0)

    private fun readLibraries() {
        brushLibraries = session?.brushLibraries().orEmpty()
        // the cards' strokes go by place, which may have changed
        cardPreviews.clear()
        cardPreviewsLoading.clear()
    }

    /** Library cards' brush strokes, drawn small, by "library-set-index". */
    val cardPreviews = mutableStateMapOf<String, ImageBitmap>()
    private val cardPreviewsLoading = HashSet<String>()

    /** Renders brush [index] of set [set] of library [library] small for its card, once, off the main thread. */
    fun loadCardPreview(library: Int, set: Int, index: Int) {
        val key = "$library-$set-$index"
        if (cardPreviews.containsKey(key) || !cardPreviewsLoading.add(key)) return
        val s = session ?: return
        viewModelScope.launch {
            val image = withContext(Dispatchers.Default) {
                val t = s.brushLibraryPreview(library.toUInt(), set.toUInt(), index.toUInt(), 212u, 65u) ?: return@withContext null
                val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                bitmap.asImageBitmap()
            }
            if (image != null && cardPreviewsLoading.contains(key)) cardPreviews[key] = image
        }
    }

    /**
     * Runs [work] on the libraries off the main thread (it reads and writes their files), then
     * reads them again; [changed]: the library in use may be another, so everything shown of it
     * is read again. Tells [failure] if it didn't work.
     */
    private fun libraryWork(changed: Boolean, failure: String, work: (CanvasSession) -> Boolean) {
        val s = session ?: return
        viewModelScope.launch {
            val ok = withContext(Dispatchers.IO) { brushLibraryWrites.withLock { runCatching { work(s) }.getOrDefault(false) } }
            if (!ok) message = failure
            if (ok && changed && session === s) {
                libraryChanged()
                shownSet = currentBrush?.set?.toInt()?.coerceIn(0, (brushSets.size - 1).coerceAtLeast(0)) ?: 0
            }
            readLibraries()
        }
    }

    /** Brings library [i] into use and shows it. */
    fun openLibrary(i: Int) {
        showingLibraries = false
        if (brushLibraries.getOrNull(i)?.current == true) return
        libraryWork(true, "This library can't be opened.") { it.openBrushLibrary(i.toUInt()) }
    }

    fun renameLibrary(i: Int, name: String) {
        renamingLibrary = null
        if (name.isBlank() || brushLibraries.getOrNull(i)?.name == name.trim()) return
        libraryWork(false, "The library couldn't be renamed.") { it.renameBrushLibrary(i.toUInt(), name) }
    }

    fun newLibrary() = libraryWork(false, "A new library couldn't be made.") { it.newBrushLibrary() != null }

    fun duplicateLibrary(i: Int) = libraryWork(false, "The library couldn't be copied.") { it.duplicateBrushLibrary(i.toUInt()) != null }

    fun deleteLibrary(i: Int) {
        deletingLibrary = null
        libraryWork(brushLibraries.getOrNull(i)?.current == true, "The library couldn't be deleted.") { it.deleteBrushLibrary(i.toUInt()) }
    }

    /** The library as it ships, back beside the others. */
    fun restoreLibraries() = libraryWork(false, "The library couldn't be put back.") { it.restoreStockBrushLibrary() != null }

    /** A new set at the top of the library, shown, with its name ready to edit. */
    fun newBrushSet() {
        val s = session ?: return
        shownSet = s.newBrushSet().toInt()
        libraryChanged()
        renamingSet = shownSet
    }

    fun renameBrushSet(i: Int, name: String) {
        renamingSet = null
        if (session?.renameBrushSet(i.toUInt(), name) == true) libraryChanged()
    }

    fun changeBrushSetIcon(i: Int, icon: Int) {
        if (session?.setBrushSetIcon(i.toUInt(), icon.toUInt()) == true) libraryChanged()
    }

    /**
     * Moves set [from] to place [to] (a set held and dragged onto another); the shown set stays
     * shown, and what is held by place goes with its set.
     */
    fun moveBrushSet(from: Int, to: Int) {
        if (from == to || session?.moveBrushSet(from.toUInt(), to.toUInt()) != true) return
        // past the end is the last place, as the core takes it
        val at = to.coerceAtMost(brushSets.lastIndex)
        val moved = { set: Int -> placeAfterSetMove(set, from, at) }
        if (shownSet != RECENT_SET) shownSet = moved(shownSet)
        lastBrush = lastBrush?.let { (set, index) -> moved(set.toInt()).toUInt() to index }
        swipedBrush = null
        // no brush changed: their sample strokes go with their sets, not drawn again
        val place = { key: String -> key.substringBefore('-').toIntOrNull()?.let { "${moved(it)}-${key.substringAfter('-')}" } ?: key }
        val strokes = previews.mapKeys { place(it.key) }
        val shaded = shadedNames.mapKeys { place(it.key) }
        libraryChanged()
        previews.putAll(strokes)
        shadedNames.putAll(shaded)
    }

    fun duplicateBrushSet(i: Int) {
        shownSet = session?.duplicateBrushSet(i.toUInt())?.toInt() ?: return
        libraryChanged()
    }

    fun deleteBrushSet(i: Int) {
        if (session?.deleteBrushSet(i.toUInt()) != true) return
        if (shownSet >= i) shownSet = (shownSet - 1).coerceAtLeast(0)
        libraryChanged()
    }

    /**
     * A brush, or (no brush) the shown set, written to a brush or set file to share. The core writes
     * the file itself, a brush at a time (nothing of it comes through here); a set shows the export
     * card meanwhile, its pie following the brushes written, and its Cancel stops it.
     */
    suspend fun brushFileToShare(b: BrushInfo?): File? {
        val s = session ?: return null
        val name = b?.name ?: brushSets.getOrNull(shownSet)?.name ?: return null
        val file = File(exportFolder(), brushFileName(name, single = b != null))
        if (b != null) {
            val written = withContext(Dispatchers.IO) {
                runCatching { s.writeBrushFile(b.set, b.index, file.path) }.onFailure { AppLog.e(TAG, "sharing a brush", it) }.isSuccess
            }
            if (!written) showNotice("This brush couldn't be shared.", warning = true)
            return file.takeIf { written }
        }
        val set = shownSet.toUInt()
        val writing = io.github.artcraftandroid.procraft.core.BrushFileWriting()
        return withCard("This brush set couldn't be shared.", writing::progress, writing::cancel, what = "brush set", discard = { it.delete() }) {
            withContext(Dispatchers.IO) {
                runCatching { s.writeBrushSetFile(set, file.path, writing) }
                    .onFailure { if (!exportCancelled) AppLog.e(TAG, "sharing a brush set", it) }
                    .getOrNull()?.let { file }
            }
        }
    }

    /**
     * The library in use written to a library file to share, as [brushFileToShare] writes a set:
     * the export card shows meanwhile. None (and told) if it has no brushes or couldn't be written.
     */
    suspend fun libraryFileToShare(): File? {
        val s = session ?: return null
        val safe = libraryName.replace(Regex("[^A-Za-z0-9 _-]"), "_").ifBlank { "Brushes" }
        val file = File(exportFolder(), "$safe.$BRUSH_LIBRARY_EXTENSION")
        val writing = io.github.artcraftandroid.procraft.core.BrushFileWriting()
        return withCard("This library couldn't be shared.", writing::progress, writing::cancel, what = "brush library", discard = { it.delete() }) {
            withContext(Dispatchers.IO) {
                runCatching { s.writeBrushLibraryFile(file.path, writing) }
                    .onFailure { if (!exportCancelled) AppLog.e(TAG, "sharing a brush library", it) }
                    .getOrNull()?.let { file }
            }
        }
    }

    /** A folder of its own in the cache for a file to share, so another of the same name can't write over it while it is shared. */
    private fun exportFolder(): File = File(getApplication<Application>().cacheDir, "exports/${System.nanoTime()}").apply { mkdirs() }

    /**
     * Opens the system's file picker for a brush, set or library file to import (set by the
     * activity, whose picker hands what is picked to [importBrushes]): kept by the activity rather
     * than the library, so the file still comes in if the library has closed meanwhile, or the
     * system ended the app while the picker was up and started it again.
     */
    var pickBrushFile: (() -> Unit)? = null

    /**
     * Prefs' Pocket / Full: the switch to the phone interface, given by the activity (an app with
     * both); it hears the folder of the artwork that was open, saved and closed first. None given, no row.
     */
    var switchToPhone: ((String?) -> Unit)? = null

    /**
     * Leaves for the other interface: the artwork open saved and closed as the gallery's button
     * closes it (a save that fails asks first: staying, nothing switches), then [then] hears its
     * folder, none if the gallery showed.
     */
    fun leaveForSwitch(then: (String?) -> Unit) {
        if (session == null) return then(null)
        val dir = artworkDir?.path
        closeArtwork { then(dir) }
    }

    /**
     * Opens the artwork saved in [dir] (one the phone interface had open as it switched here) once
     * the window has its size, as the Recent artwork widget's; nothing if it isn't in the gallery
     * or one is open.
     */
    fun openFolder(dir: File) {
        if (opening || session != null) return
        viewModelScope.launch {
            var waited = 0L
            while (windowPx.width <= 1 && waited < WINDOW_WAIT_MS) {
                kotlinx.coroutines.delay(CANVAS_POLL_MS)
                waited += CANVAS_POLL_MS
            }
            val a = withContext(Dispatchers.IO) { store.artworkAt(dir) } ?: return@launch
            openArtwork(a)
        }
    }

    /**
     * A brush, set or library file from elsewhere, with the import card: it joins the library and
     * its set is shown, or comes in as a library of its own, in use (not if the card's Cancel was
     * tapped meanwhile).
     */
    fun importBrushes(uri: android.net.Uri) {
        viewModelScope.launch {
            if (importBusy || exportShown != null) return@launch
            val name = withContext(Dispatchers.IO) { fileName(uri) }
            importNotice = null
            val made = withImportCard(name ?: "Untitled") { importBrushesFrom(uri, name) }
            // once the card has gone: what came in, or what a plugin's brush engine couldn't do
            if (made != null) importNotice?.let { tellImport(it) }
            importNotice = null
        }
    }

    /**
     * What a plugin's brush engine having had the last brush file says, a title (when it went wrong)
     * and its text: how many brushes came in, or that the file was too much for it and they came in
     * with the built-in reader (told once the card has gone).
     */
    private var importNotice: Pair<String?, String>? = null

    /** What a plugin's brush engine couldn't do with a brush file, asked to be read (a title and its text). */
    var importTrouble by mutableStateOf<Pair<String, String>?>(null)

    /** [notice] told: what went wrong with an OK, what came in passing by under the top bar. */
    private fun tellImport(notice: Pair<String?, String>) {
        val (title, text) = notice
        if (title != null) importTrouble = title to text else message = text
    }

    /** What a brush file's reading has to say once a plugin's brush engine has had it, if anything. */
    private fun noticeOf(reading: io.github.artcraftandroid.procraft.core.BrushFileReading): Pair<String?, String>? =
        reading.notice()?.let { reading.noticeTitle() to it }

    /**
     * The core told how much memory the device can spare now, for what a plugin's brush engine may
     * take importing a file: what is available over the point the system starts closing apps.
     */
    private fun tellMemoryAvailable() {
        val manager = getApplication<Application>().getSystemService(android.content.Context.ACTIVITY_SERVICE)
            as? android.app.ActivityManager ?: return
        val info = android.app.ActivityManager.MemoryInfo()
        manager.getMemoryInfo(info)
        io.github.artcraftandroid.procraft.core.setMemoryAvailable(maxOf(0L, info.availMem - info.threshold).toULong())
    }

    /**
     * The brushes in the file at [uri], called [name]: copied into the cache first (streamed
     * through, so a set of a gigabyte and more is never held in memory), then read from there a
     * brush at a time (see [addBrushesFile]).
     */
    private suspend fun importBrushesFrom(uri: android.net.Uri, name: String?) {
        val copy = withContext(Dispatchers.IO) { cacheCopy(uri) }
        if (copy == null) {
            if (!importCancelled) message = if (copyNoRoom) NO_ROOM_TO_IMPORT else "This file could not be read."
            return
        }
        try {
            addBrushesFile(copy, name)
        } finally {
            withContext(Dispatchers.IO) { copy.delete() }
        }
    }

    /**
     * The brushes in [file] (a copy in the cache), called [name], into the library (a set of their
     * own, or a brush at the top of a set, shown), or with no canvas open the file kept (moved out
     * of the cache) until one opens; told when it has none. The shared core tells the kinds apart
     * and reads a brush, set or library file a brush at a time off the main thread, the import
     * card's pie following it; they join the library here, once nothing holds a place in it.
     */
    private suspend fun addBrushesFile(file: File, name: String?) {
        val s = session
        if (s == null) {
            // ours are told by the names in the zip; another app's file is read to see that it holds any
            val ours = withContext(Dispatchers.IO) { io.github.artcraftandroid.procraft.core.zipFileKind(file.path) } ==
                io.github.artcraftandroid.procraft.core.ZipKind.Brushes
            // what the core says of a file it read none in (a picture without codes it could read)
            var said: String? = null
            val any = ours || io.github.artcraftandroid.procraft.core.BrushFileReading().let { reading ->
                try {
                    (readBrushesFile(file, name, reading)?.also { it.destroy() } != null).also { said = reading.notice() }
                } finally {
                    reading.destroy()
                }
            }
            if (importCancelled) return
            if (!any) {
                message = said ?: "This file has no brushes in it."
                return
            }
            val kept = withContext(Dispatchers.IO) {
                pendingBrushDir.mkdirs()
                val to = File(pendingBrushDir, pendingBrushFileName(System.nanoTime(), name ?: "Imported.$BRUSH_EXTENSION"))
                file.renameTo(to) || runCatching { file.copyTo(to) }.isSuccess
            }
            message = if (kept) "Brushes will be added to the library when a canvas opens." else NO_ROOM_TO_IMPORT
            return
        }
        val reading = io.github.artcraftandroid.procraft.core.BrushFileReading()
        try {
            val read = readBrushesFile(file, name, reading)
            if (importCancelled) {
                read?.destroy()
                message = IMPORT_CANCELLED
                return
            }
            if (read == null) {
                message = reading.notice() ?: "This file has no brushes in it."
                return
            }
            // plugins' brush engines make theirs of the file here too, off the main thread, with what an
            // import may take; the card follows how much of the file they have read
            tellMemoryAvailable()
            importReading = reading
            withContext(Dispatchers.Default) { runCatching { s.makeEngineBrushes(read, reading) } }
            importReading = null
            if (importCancelled) {
                read.destroy()
                message = IMPORT_CANCELLED
                return
            }
            importNotice = noticeOf(reading)
            brushesRead += read
            addBrushesRead()
        } finally {
            importReading = null
            reading.destroy()
        }
    }

    /**
     * The brushes in [file], called [name], read off the main thread a brush at a time, the import
     * card's pie following from where the copy left it; its Cancel stops the reading. None if it
     * holds none (or it was stopped).
     */
    private suspend fun readBrushesFile(
        file: File,
        name: String?,
        reading: io.github.artcraftandroid.procraft.core.BrushFileReading? = null,
    ): io.github.artcraftandroid.procraft.core.BrushesRead? {
        val ours = reading == null
        val reading = reading ?: io.github.artcraftandroid.procraft.core.BrushFileReading()
        val from = importStep
        val following = viewModelScope.launch {
            while (true) {
                if (importCancelled) reading.cancel()
                importStep = from + (1f - from) * reading.progress()
                kotlinx.coroutines.delay(EXPORT_POLL_MS)
            }
        }
        return try {
            withContext(Dispatchers.Default) {
                runCatching { io.github.artcraftandroid.procraft.core.readBrushesFile(file.path, name, reading) }
                    .onFailure { AppLog.e("ProCraft", "reading a brush file", it) }
                    .getOrNull()
            }
        } finally {
            following.cancel()
            if (ours) reading.destroy()
        }
    }

    /** Brushes read from files, waiting to join the library. */
    private val brushesRead = mutableListOf<io.github.artcraftandroid.procraft.core.BrushesRead>()

    /** The library's Delete question is up (it holds a brush or set by its place). */
    var brushQuestionOpen = false
        set(open) {
            field = open
            if (!open) addBrushesRead()
        }

    /**
     * Brushes read meanwhile join the library (a set of their own at the top, or a brush at the
     * top of a set), that set shown; not while the studio or the Delete question holds a brush
     * by its place, which they would move: then once that ends.
     */
    fun addBrushesRead() {
        val s = session ?: return
        if (studioOpen || brushQuestionOpen || brushesRead.isEmpty()) return
        if (shownSet == RECENT_SET) shownSet = currentBrush?.set?.toInt() ?: 0
        for (read in brushesRead.toList()) {
            // a library of its own is brought into use off the main thread (its files written)
            if (read.isLibrary()) {
                libraryWork(true, "This library couldn't be added.") { it.addBrushesRead(read, 0u) != null }
                continue
            }
            s.addBrushesRead(read, shownSet.toUInt())?.let { shownSet = it.toInt() }
        }
        brushesRead.clear()
        libraryChanged()
    }

    /** Whether a file named [name] holds another app's brushes (see [OTHER_BRUSH_EXTENSIONS]). */
    private fun isOtherBrushFile(name: String) = OTHER_BRUSH_EXTENSIONS.any { name.endsWith(".$it", ignoreCase = true) }

    /** The reading of the files kept for a canvas, while it goes on. */
    private var pendingBrushesReading: Job? = null

    /**
     * Brush files kept while no canvas was open, each joining the library once read: off the main
     * thread, as a big set takes seconds. A file stays for the next canvas if this one closes first.
     * One that closed the app as it was read is let go, not read again at every canvas opened.
     */
    private fun addPendingBrushes() {
        if (pendingBrushesReading?.isActive == true) return
        pendingBrushesReading = viewModelScope.launch {
            var any = false
            // (no other reading of them goes on: one still marked as read closed the app)
            var unread = withContext(Dispatchers.IO) { dropUnreadPendingBrushFiles(pendingBrushDir) } > 0
            while (session != null) {
                val (f, name) = withContext(Dispatchers.IO) { takePendingBrushFile(pendingBrushDir) } ?: break
                var done = false
                try {
                    tellMemoryAvailable()
                    val reading = io.github.artcraftandroid.procraft.core.BrushFileReading()
                    val read = withContext(Dispatchers.Default) {
                        // named after the set, for another app's (kept as .abr by earlier versions); a
                        // big set read a brush at a time, never whole
                        runCatching {
                            io.github.artcraftandroid.procraft.core.readBrushesFile(f.path, name.substringAfter('-'), null)
                                ?.also { r -> session?.makeEngineBrushes(r, reading) }
                        }.getOrNull()
                    }
                    // what a plugin's brush engine couldn't do with it is told (what came in is said below)
                    noticeOf(reading)?.takeIf { it.first != null }?.let { tellImport(it) }
                    reading.destroy()
                    if (session == null) break
                    if (read != null) {
                        brushesRead += read
                        addBrushesRead()
                        any = true
                    } else {
                        unread = true
                    }
                    done = true
                    withContext(Dispatchers.IO) { f.delete() }
                } finally {
                    // the canvas closed (or the reading was stopped) first: it waits for the next
                    if (!done) withContext(NonCancellable + Dispatchers.IO) { putBackPendingBrushFile(f, name) }
                }
            }
            if (unread) {
                message = "A brush file couldn't be read."
            } else if (any) {
                message = "Brushes added to the library."
            }
        }
    }

    private val pendingBrushDir get() = File(getApplication<Application>().filesDir, "pending-brushes")

    fun chooseBrush(b: BrushInfo) {
        val s = session ?: return
        val before = currentBrush
        if (s.selectBrush(b.set, b.index)) {
            if (before != null && (before.set != b.set || before.index != b.index)) lastBrush = before.set to before.index
            currentBrush = s.currentBrush()
            readSliders()
            keepChoices(s)
        }
    }

    /** Reads the Recent set again: painting adds to it. */
    fun readRecentBrushes() {
        recentBrushes = session?.recentBrushes().orEmpty()
    }

    /** Pins a brush of the Recent set there, or unpins it. */
    fun pinRecentBrush(b: BrushInfo, pinned: Boolean) {
        val s = session ?: return
        if (!s.pinRecentBrush(b.set, b.index, pinned)) return
        recentBrushes = s.recentBrushes()
        keepChoices(s)
    }

    /** Takes a brush out of the Recent set. */
    fun clearRecentBrush(b: BrushInfo) {
        val s = session ?: return
        if (!s.clearRecentBrush(b.set, b.index)) return
        recentBrushes = s.recentBrushes()
        keepChoices(s)
    }

    /** Empties the Recent set, its pinned brushes too. */
    fun clearRecentBrushes() {
        val s = session ?: return
        s.clearRecentBrushes()
        recentBrushes = emptyList()
        keepChoices(s)
    }

    /** A brush of the Recent set shown in its own set, chosen there. */
    fun findBrush(b: BrushInfo) {
        shownSet = b.set.toInt()
        chooseBrush(b)
        foundBrush = "${b.set}-${b.index}"
    }

    /** The brush chosen before the current one (set, place in it), for Previous brush. */
    private var lastBrush: Pair<UInt, UInt>? = null

    /** Back to the brush chosen before this one (and Previous brush again comes back here). */
    fun previousBrush() {
        val s = session ?: return
        val (set, index) = lastBrush ?: return
        val now = currentBrush
        if (s.selectBrush(set, index)) {
            lastBrush = now?.let { it.set to it.index }
            currentBrush = s.currentBrush()
            readSliders()
            keepChoices(s)
        }
    }

    /** Keeps the tools' brushes, the sets' choices and each brush's sliders for the next session. */
    private fun keepChoices(s: CanvasSession) {
        viewModelScope.launch(Dispatchers.IO) {
            // (begun, it ends even if the canvas goes meanwhile)
            val kept = withContext(NonCancellable) {
                brushLibraryWrites.withLock { runCatching { s.keepBrushChoices(brushesDir.path) }.getOrDefault(false) }
            }
            libraryKept(kept)
        }
    }

    /** The library couldn't be kept and that was told: not again until it is kept once more. */
    private var libraryFailing = false

    /** Tells, once until the library is kept again, that it couldn't be (the storage full, say). */
    private suspend fun libraryKept(kept: Boolean) = withContext(Dispatchers.Main) {
        if (kept) {
            libraryFailing = false
        } else if (!libraryFailing) {
            libraryFailing = true
            message = "The brush library couldn't be kept. The storage may be full."
        }
    }

    /**
     * Whether [b] shows highlighted: the brush in use alone. A set opened makes the brush last
     * chosen in it the one in use (see [showSet]), so another set's choice never shows chosen.
     */
    fun highlighted(b: BrushInfo): Boolean = isBrushInUse(b, currentBrush)

    // the brush studio

    fun studio(key: String): Float = studioValues[key]

    /** The rows the plugins that are on add to the brush studio, kept with each brush. */
    fun pluginBrushControls(): List<io.github.artcraftandroid.procraft.core.PluginBrushControl> =
        pluginList.filter { it.on && it.problem == null }.flatMap { it.brushControls }

    /** The studio's brush is a dual brush, and its second part shows. */
    var studioDual by mutableStateOf(false)
        private set
    var studioSecond by mutableStateOf(false)
        private set
    /** Its two parts' sample strokes, and how they combine. */
    var studioParts by mutableStateOf<List<ImageBitmap?>>(listOf(null, null))
        private set
    var studioCombineMode by androidx.compose.runtime.mutableIntStateOf(0)
        private set
    /** The page the part not shown was left on. */
    private var otherPartTab = 0
    private var studioPartsJob: Job? = null

    /** Shows a dual brush's first or [second], each on the page it was left on. */
    fun showStudioPart(second: Boolean) {
        val s = session ?: return
        if (second == studioSecond) return
        studioSecond = second
        s.studioShowSecond(second)
        otherPartTab = studioTab.also { studioTab = otherPartTab }
        readStudio()
    }

    fun changeStudioCombineMode(mode: Int) {
        val s = session ?: return
        s.setStudioCombineMode(mode.toUInt())
        studioCombineMode = mode
        refreshStudioPreview()
        syncPad()
    }

    /** Draws the parts' sample strokes again, a moment after the last change. */
    private fun refreshStudioParts() {
        val s = session ?: return
        if (!studioDual) return
        studioPartsJob?.cancel()
        studioPartsJob = viewModelScope.launch {
            kotlinx.coroutines.delay(STUDIO_PREVIEW_DELAY_MS)
            val parts = withContext(Dispatchers.Default) {
                listOf(false, true).map { second ->
                    previewOf { s.studioPartPreview(second, 680u, 222u) }?.let { t ->
                        val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                        bitmap.asImageBitmap()
                    }
                }
            }
            // (a part whose ask gave way to a newer one keeps the stroke it shows)
            if (studioOpen) studioParts = parts.mapIndexed { i, part -> part ?: studioParts.getOrNull(i) }
        }
    }

    /** Opens the studio on the current tool's brush. */
    fun openStudio() {
        val s = session ?: return
        // a brush a plugin's brush engine draws opens in that plugin's own studio
        s.brushStudioAction()?.let {
            runPluginAction(it)
            return
        }
        // the brush library stays open under it, so Cancel and Done go back to it
        if (panel != Panel.BRUSHES) closePanels()
        studioName = s.studioBegin()
        studioDual = s.studioIsDual()
        studioSecond = false
        otherPartTab = 0
        studioCombineMode = s.studioCombineMode().toInt()
        // each visit's pad paints in white, black with the light interface
        padColor = if (lightInterface) PAD_BLACK else PAD_WHITE
        readStudio()
        studioOpen = true
    }

    /** Names the studio's brush as it is typed: Done keeps the name, Cancel puts the old one back. */
    fun renameStudio(name: String) {
        session?.setStudioName(name)?.let { studioName = it }
    }

    private fun readStudio() {
        val s = session ?: return
        val keys = io.github.artcraftandroid.procraft.ui.STUDIO_KEYS + pluginBrushControls().map { it.key }
        s.studioSettings(keys).forEachIndexed { i, v -> studioValues[keys[i]] = v }
        studioCurve = s.studioCurve().chunked(2).filter { it.size == 2 }.map { Offset(it[0], it[1]) }
        readStudioSources()
        readStudioAbout()
        refreshStudioPreview()
    }

    /** Who made the studio's brush, and when its reset point was made: its About page. */
    class BrushAbout(val author: String, val picture: ImageBitmap?, val signature: ImageBitmap?, val resetMade: Long?)

    var studioAbout by mutableStateOf<BrushAbout?>(null)
        private set

    private fun readStudioAbout() {
        val a = session?.studioAbout() ?: return
        val picture = { png: ByteArray? -> png?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }
        studioAbout = BrushAbout(a.author, picture(a.picture), picture(a.signature), a.resetMade)
    }

    /** Sets the studio's brush aside as it is now, for resetting it to go back to. */
    fun newResetPoint() {
        session?.studioNewResetPoint()
        readStudioAbout()
    }

    fun setStudio(key: String, value: Float) {
        studioValues[key] = value
        session?.setStudioSetting(key, value)
        // the spacing sets how big the brush may be, so where the size controls sit
        if (key == "spacing") session?.let { s ->
            val keys = listOf("max_size", "min_size", "most_size")
            s.studioSettings(keys).forEachIndexed { i, v -> studioValues[keys[i]] = v }
        }
        refreshStudioPreview()
        syncPad()
    }

    /** Studio control [key]'s own pressure curve (none while it has none). */
    fun studioSliderCurve(key: String): List<Offset>? =
        session?.studioSliderCurve(key)?.takeIf { it.size >= 4 }?.chunked(2) { Offset(it[0], it[1]) }

    /** Gives studio control [key] its own pressure curve through [points], or takes it away (none). */
    fun setStudioSliderCurve(key: String, points: List<Offset>?) {
        session?.setStudioSliderCurve(key, points?.flatMap { listOf(it.x, it.y) } ?: emptyList())
        refreshStudioPreview()
        syncPad()
    }

    // the studio brush's shape, grain and material images

    /** The images the studio brush's sources use (white on black), by kind, for their rows; none for the round tip, no grain or a material's amount all over. */
    var studioSources by mutableStateOf<Map<SourceKind, ImageBitmap>>(emptyMap())
        private set

    /** The editor open for the studio brush's source of this kind, if one is. */
    var sourceEditing by mutableStateOf<SourceKind?>(null)

    val studioShapeLibrary by lazy { io.github.artcraftandroid.procraft.core.studioSourceLibrary(false) }
    val studioGrainLibrary by lazy { io.github.artcraftandroid.procraft.core.studioSourceLibrary(true) }

    /** The grains for plugin controls, in the order of their saved indices. */
    val grainLibrary by lazy {
        io.github.artcraftandroid.procraft.core.sourceLibrary(true).map { it.name to sourceBitmap(it.pixels, shape = false) }
    }

    private fun readStudioSources() {
        val s = session ?: return
        val images = SourceKind.entries.mapNotNull { k -> sourceBitmap(s.studioSourcePicture(k), shape = k == SourceKind.SHAPE)?.let { k to it } }
        studioSources = images.associate { (k, b) -> k to small(b, SOURCE_ROW_PX) }
        studioSourcesBig = images.associate { (k, b) -> k to small(b, SOURCE_BOX_PX) }
    }

    /** The same images as big as the landscape studio's square shows them. */
    var studioSourcesBig by mutableStateOf<Map<SourceKind, ImageBitmap>>(emptyMap())
        private set

    /** [image] shrunk by halves to about [side] pixels across, each step averaging, so fine detail evens out. */
    private fun small(image: ImageBitmap, side: Int): ImageBitmap {
        var b = image.asAndroidBitmap()
        while (b.width >= side * 2) b = Bitmap.createScaledBitmap(b, b.width / 2, b.height / 2, true)
        return b.asImageBitmap()
    }

    /** The image the studio brush's [kind] of source uses now: square greyscale, white = paint; empty for the round tip, no grain or the amount all over. */
    fun studioSourcePixels(kind: SourceKind): ByteArray = session?.studioSourcePicture(kind) ?: ByteArray(0)

    /** A source image at the size a brush always holds, quick enough to make repeat as a slider moves. */
    fun smallSource(pixels: ByteArray): ByteArray = io.github.artcraftandroid.procraft.core.smallSource(pixels)

    /** [pixels] made to repeat without seams (the grain editor's Auto repeat). */
    fun repeatSource(pixels: ByteArray, scale: Float, rotation: Float, overlap: Float, hardness: Float, mirror: Boolean, pyramid: Boolean): ByteArray =
        io.github.artcraftandroid.procraft.core.repeatableSource(pixels, scale, rotation, overlap, hardness, mirror, pyramid)

    /** A square greyscale image as the editors show it: a [shape] white over what is behind, a grain as its greys. */
    fun sourceBitmap(pixels: ByteArray, shape: Boolean): ImageBitmap? {
        val n = kotlin.math.sqrt(pixels.size.toDouble()).toInt()
        if (n <= 0 || n * n != pixels.size) return null
        val argb = IntArray(n * n) { i ->
            val v = pixels[i].toInt() and 0xFF
            if (shape) (v shl 24) or 0xFFFFFF else (0xFF shl 24) or (v shl 16) or (v shl 8) or v
        }
        return Bitmap.createBitmap(argb, n, n, Bitmap.Config.ARGB_8888).asImageBitmap()
    }

    suspend fun libraryThumbnail(grain: Boolean, index: Int): ImageBitmap? = withContext(Dispatchers.Default) {
        sourceBitmap(io.github.artcraftandroid.procraft.core.studioLibraryImage(grain, index.toUInt(), false), shape = false)
    }

    suspend fun librarySource(grain: Boolean, index: Int): ByteArray = withContext(Dispatchers.Default) {
        io.github.artcraftandroid.procraft.core.studioLibraryImage(grain, index.toUInt(), true)
    }

    /** [bitmap] fitted into the square on black, by its lightness (the shared core's). */
    private fun sourceFrom(bitmap: Bitmap): ByteArray {
        val (w, h) = bitmap.width to bitmap.height
        // straight RGBA, as the core takes it
        val argb = IntArray(w * h).also { bitmap.getPixels(it, 0, w, 0, 0, w, h) }
        val rgba = ByteArray(w * h * 4)
        for ((i, c) in argb.withIndex()) {
            rgba[i * 4] = (c shr 16).toByte()
            rgba[i * 4 + 1] = (c shr 8).toByte()
            rgba[i * 4 + 2] = c.toByte()
            rgba[i * 4 + 3] = (c ushr 24).toByte()
        }
        return io.github.artcraftandroid.procraft.core.sourceFromPicture(rgba, w.toUInt(), h.toUInt())
    }

    /** A picture from elsewhere as a source image; none if it can't be read. */
    suspend fun decodeSource(uri: android.net.Uri): ByteArray? = sourceOrSay("importing a picture into a source editor") { decodedSource(uri) }

    /**
     * What [make] gives, or none if it fails in any way (running out of memory too): the editor
     * says so and stays open rather than the app closing.
     */
    private suspend fun sourceOrSay(doing: String, make: suspend () -> ByteArray?): ByteArray? = try {
        make()
    } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
    } catch (e: Throwable) {
        AppLog.e(TAG, doing, e)
        message = "This picture couldn't be used."
        null
    }

    private suspend fun decodedSource(uri: android.net.Uri): ByteArray? {
        val bitmap = withContext(Dispatchers.IO) {
            runCatching {
                val resolver = getApplication<Application>().contentResolver
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
                var sample = 1
                while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 2048) sample *= 2
                resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample }) }
            }.getOrNull()
        }
        if (bitmap == null) {
            message = "This picture can't be opened."
            return null
        }
        return withContext(Dispatchers.Default) { sourceFrom(bitmap) }
    }

    /** A picture on the clipboard as a source image; none if there isn't one. */
    suspend fun pastedSource(): ByteArray? = sourceOrSay("pasting into a source editor") { clipboardSource() }

    private suspend fun clipboardSource(): ByteArray? {
        val clip = runCatching { systemClipboard?.primaryClip }.getOrNull()?.takeIf { it.itemCount > 0 }
        val uri = clip?.getItemAt(0)?.uri
        // what was cut or copied here, unless another app's picture went on the clipboard since
        val own = clipboard
        val others = uri != null && pastesSystemPicture(uri == clipUri, clip?.description?.timestamp ?: 0L, own != null, clipboardAt, clipPutAt)
        if (own != null && !others) {
            val source = withContext(Dispatchers.Default) { io.github.artcraftandroid.procraft.core.sourceFromCopy(own) }
            if (source.isNotEmpty()) return source
        }
        if (uri == null) {
            message = "There's no picture to paste."
            return null
        }
        return decodedSource(uri)
    }

    /** The editor's tick: the studio brush's [kind] of source becomes [pixels], or shipped image [shipped]. */
    fun keepStudioSource(kind: SourceKind, pixels: ByteArray, shipped: Int?) {
        val s = session ?: return
        val changed = when {
            shipped != null -> s.setStudioLibrarySource(kind, shipped.toUInt())
            pixels.isNotEmpty() -> s.setStudioSource(kind, pixels)
            else -> false
        }
        sourceEditing = null
        if (changed) sourceChanged()
    }

    private fun sourceChanged() {
        readStudioSources()
        refreshStudioPreview()
        syncPad()
    }

    /** The drawing pad's canvas is made: dark, painting with the brush being edited, keeping its strokes. */
    fun startPad(p: CanvasSession) {
        pad = p
        val back = if (lightInterface) PAD_BACK_LIGHT else PAD_BACK
        p.setBackgroundColor(back, back, back, true)
        p.keepStrokes()
        syncPad()
    }

    /**
     * The pad has drawn its first frame: it shows the brush's sample scribble, flat or on the sphere
     * (drawn again here: a sphere asked for before now had nothing to draw on).
     */
    fun padReady(p: CanvasSession) {
        if (pad !== p) return
        p.showSphere(padSphere)
        p.drawSampleScribble()
    }

    /** The pad shown as a sphere with the brush's materials (the Materials page, or the 3D preview on). */
    var padSphere = false
        private set

    fun showPadSphere(shown: Boolean) {
        padSphere = shown
        pad?.showSphere(shown)
    }

    /** The pad menu's 3D preview: the pad a sphere on every page, kept from one session to the next. */
    private var pad3dState by mutableStateOf(interfacePrefs.getBoolean(PAD_3D, false))
    var pad3d: Boolean
        get() = pad3dState
        set(on) {
            pad3dState = on
            interfacePrefs.edit().putBoolean(PAD_3D, on).apply()
        }

    /** The pad paints with the brush as it is now, and what is on it is drawn again that way. */
    private fun syncPad() {
        val p = pad ?: return
        val s = session ?: return
        val c = PAD_COLORS.getOrElse(padColor) { 0xFFFFFF }
        // drawn again on the core's own thread: a slider dragged doesn't wait for it
        p.syncPad(s, ((c shr 16) and 0xFF) / 255f, ((c shr 8) and 0xFF) / 255f, (c and 0xFF) / 255f)
    }

    fun choosePadColor(i: Int) {
        padColor = i
        syncPad()
    }

    fun clearPad() {
        pad?.forgetStrokes()
        pad?.clearLayer()
        padMenuOpen = false
    }

    fun changeStudioCurve(points: List<Offset>) {
        studioCurve = points
        session?.setStudioCurve(points.flatMap { listOf(it.x, it.y) })
        refreshStudioPreview()
        syncPad()
    }

    /** Whether a plugin sets brushes at random: the studio shows Randomise. */
    val randomisesBrushes: Boolean
        get() {
            // read again as the plugins change
            pluginList
            return plugins.randomisesBrushes()
        }

    /** The studio's brush set at random, as a plugin says. */
    fun randomiseStudio() {
        if (session?.studioRandomise() != true) return
        readStudio()
        syncPad()
    }

    /** Every control back to how the brush ships. */
    fun resetStudio() {
        session?.studioReset()
        readStudio()
        syncPad()
        padMenuOpen = false
    }

    /** The dual brush the studio has open parted into its two brushes: the studio closes keeping its edits, and the second follows the first in the set. */
    fun uncombineStudio() {
        val s = session ?: return
        val brush = currentBrush ?: return
        closeStudio(keep = true)
        if (s.uncombineBrush(brush.set, brush.index)) libraryChanged()
    }

    /** Closes the studio: [keep] keeps the edits, otherwise the brush goes back to how it opened. */
    fun closeStudio(keep: Boolean) {
        session?.studioEnd(keep)
        // a new brush cancelled is thrown away
        if (!keep && studioNew) currentBrush?.let { session?.deleteBrush(it.set, it.index) }
        studioNew = false
        studioOpen = false
        padShown = false
        padMenuOpen = false
        // the pad's canvas goes with the studio
        val p = pad
        pad = null
        padHolder = null
        p?.detachWindow()
        p?.destroy()
        studioPreview = null
        libraryChanged()
        readSliders()
        // brushes read while the studio was open join the library now
        addBrushesRead()
    }

    /**
     * Draws the brush's sample stroke again, a moment after the last change. The core draws only
     * the newest one asked for: those still waiting when a slider moves on come back with none
     * (the stroke shown stays until the newest is drawn).
     */
    private fun refreshStudioPreview() {
        val s = session ?: return
        refreshStudioParts()
        studioPreviewJob?.cancel()
        studioPreviewJob = viewModelScope.launch {
            kotlinx.coroutines.delay(STUDIO_PREVIEW_DELAY_MS)
            val image = withContext(Dispatchers.Default) {
                val t = previewOf { s.studioPreview(1060u, 324u) } ?: return@withContext null
                val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                bitmap.asImageBitmap()
            }
            if (image != null && studioOpen) studioPreview = image
        }
    }

    /**
     * The sample strokes asked of the core, [PREVIEWS_AT_ONCE] at a time (it draws those it must one at a time, and reads
     * those kept or bundled side by side), waited for here without holding a thread. One at a time, a screen of rows
     * took each one's turn and the main thread's twice over.
     */
    private val previewTurns = kotlinx.coroutines.sync.Semaphore(PREVIEWS_AT_ONCE)

    /**
     * A sample stroke from the core, or none if drawing it failed there (said in the log): a brush
     * shown without its preview, never the app closing for it.
     */
    private fun previewOf(draw: () -> io.github.artcraftandroid.procraft.core.ThumbnailImage?) =
        try {
            draw()
        } catch (fault: io.github.artcraftandroid.procraft.core.InternalException) {
            AppLog.e("ProCraft", "a brush's sample stroke failed in the core", fault)
            null
        }

    /**
     * Renders the brush's sample stroke once, off the main thread. Called from the brush's row: a row
     * scrolled away before its turn comes draws none, so a fling through a long library doesn't
     * leave the rows it stops on waiting behind every row it passed.
     */
    suspend fun loadPreview(b: BrushInfo) {
        val key = "${b.set}-${b.index}"
        if (previews.containsKey(key)) return
        val s = session ?: return
        val round = previewRound
        previewTurns.withPermit {
            if (previews.containsKey(key) || round != previewRound) return
            // once begun it is drawn and kept, even if the row has gone meanwhile
            withContext(kotlinx.coroutines.NonCancellable) {
                // (on the threads made for waiting: one may wait its turn to be drawn in the core)
                val made = withContext(Dispatchers.IO) {
                    // half the sample stroke's own canvas: the cell shows it across its width
                    val t = previewOf { s.brushPreview(b.set, b.index, 530u, 162u) } ?: return@withContext null
                    // whether the stroke runs under the name: the name's box (19.5 in, 14 to 26 down, about
                    // 7.7 a letter wide, in a cell the picture fills 80 high and 261.7 wide) covered more
                    // than 2/255 on average
                    val k = 162f / 80f
                    val x0 = ((19.5f + 6.85f) * k).toInt()
                    val x1 = ((19.5f + 6.85f + 7.7f * b.name.length) * k).toInt().coerceAtMost(530)
                    val y0 = (14f * k).toInt()
                    val y1 = (26f * k).toInt()
                    var cover = 0L
                    for (y in y0 until y1) for (x in x0 until x1) cover += t.rgba[(y * 530 + x) * 4 + 3].toInt() and 0xFF
                    val under = x1 > x0 && cover > 2L * (x1 - x0) * (y1 - y0)
                    val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                    bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                    val look = runCatching { s.brushPreviewLook(b.set, b.index) }.getOrNull()
                    Triple(bitmap.asImageBitmap(), under, look)
                }
                if (made != null && round == previewRound) keepPreview(key, made.first, made.second, made.third)
            }
        }
    }

    fun changeSize(value: Float) {
        size = value
        session?.setBrushSize(value)
    }

    /** The current brush's saved sizes and opacities: the side sliders' notches (0..1). */
    var sizeNotches by mutableStateOf<List<Float>>(emptyList())
        private set
    var opacityNotches by mutableStateOf<List<Float>>(emptyList())
        private set

    /** The notch [value] is on, of the size or opacity slider's ([size]), if any. */
    fun notchAt(size: Boolean, value: Float): Float? = session?.sliderNotchAt(size, value)

    /** Whether the slider's panel offers to save its value: not when it is on a notch or the slider is full. */
    fun canSaveNotch(size: Boolean): Boolean = session?.canSaveSliderNotch(size) == true

    /** The slider panel's button: saves the value as a notch, or takes away the notch it is on. */
    fun toggleNotch(size: Boolean) {
        val s = session ?: return
        s.toggleSliderNotch(size)
        readNotches()
        keepBrushLibrary(s)
    }

    /** The session whose library a write yet to start will keep. */
    private val libraryKeepWaiting = java.util.concurrent.atomic.AtomicReference<CanvasSession?>(null)

    /**
     * Keeps the library as it is now, with the brushes in use, in its folder, off the main thread.
     * Each write takes the library as it is when it runs, so one waiting already covers this
     * change: a run of them (sets dragged about) costs two writes of a large library, not one each,
     * and every write holds the core for as long as it reads the library.
     */
    private fun keepBrushLibrary(s: CanvasSession) {
        if (libraryKeepWaiting.getAndSet(s) === s) return
        viewModelScope.launch(Dispatchers.IO) {
            // begun, it ends even if the canvas goes meanwhile (the app closed with it open): a
            // write waiting its turn isn't dropped, and brushes just brought in are kept
            val kept = withContext(NonCancellable) {
                brushLibraryWrites.withLock {
                    libraryKeepWaiting.compareAndSet(s, null)
                    runCatching { s.keepBrushes(brushesDir.path) }.getOrDefault(false)
                }
            }
            libraryKept(kept)
        }
    }

    private fun readNotches() {
        val s = session ?: return
        sizeNotches = s.sliderNotches(true)
        opacityNotches = s.sliderNotches(false)
    }

    /** Which slider's panel shows beside it: the size's or the opacity's. */
    enum class SliderPanel { SIZE, OPACITY }

    /**
     * The panel beside a slider: it comes up as the slider is dragged or held. Held still, or
     * brought up by a tap on the thumb, it stays up when the finger lifts, for its + to be tapped,
     * until the next touch off it and the side bar ([keepsSliderPanel]), a tap on the slider's thumb
     * or a tap elsewhere on its track. Let go after a drag, it fades away ([sliderPanelFading]).
     */
    var sliderPanel by mutableStateOf<SliderPanel?>(null)

    /**
     * Whether the slider's panel is going: let go after a drag, it shrinks and fades away
     * ([io.github.artcraftandroid.procraft.ui.Motion.sliderPanelOut]), then goes (#546). Shown
     * again meanwhile, it stays.
     */
    var sliderPanelFading by mutableStateOf(false)

    /** Where the side bar and a slider's panel last were on the window (its own pixels, from its corner). */
    var sideBarOnWindow = androidx.compose.ui.geometry.Rect.Zero
    var sliderPanelOnWindow = androidx.compose.ui.geometry.Rect.Zero

    /** Whether a touch at [at] (on the window) leaves a slider's panel up: on it or the side bar. */
    fun keepsSliderPanel(at: androidx.compose.ui.geometry.Offset): Boolean =
        sliderPanelKeeps(at, sideBarOnWindow, sliderPanelOnWindow)

    /** The brush's diameter on the screen now, window pixels. */
    fun brushScreenDiameter(): Float = session?.info()?.let { it.brushDiameter * it.zoom } ?: 0f

    /** The brush's own shape as loops across its diameter (none: the round tip's circle). */
    fun brushOutline(): List<List<Float>> = session?.brushOutline() ?: emptyList()

    /** The brush's stamp as it paints, [side] pixels square, as a coverage mask (null without a canvas). */
    fun brushStamp(side: Int): androidx.compose.ui.graphics.ImageBitmap? {
        val s = session ?: return null
        val n = side.coerceIn(1, 1024)
        val alpha = s.brushStamp(n.toUInt())
        if (alpha.size < n * n) return null
        // white with the coverage as its alpha (the panel tints it)
        val colors = IntArray(n * n) { i -> (alpha[i].toInt() and 0xFF shl 24) or 0xFFFFFF }
        val bitmap = android.graphics.Bitmap.createBitmap(colors, n, n, android.graphics.Bitmap.Config.ARGB_8888)
        return bitmap.asImageBitmap()
    }

    fun changeOpacity(value: Float) {
        opacity = value
        session?.setBrushOpacity(value)
    }

    fun setColor(h: Float, s: Float, v: Float) {
        hue = h.coerceIn(0f, 1f)
        saturation = s.coerceIn(0f, 1f)
        brightness = v.coerceIn(0f, 1f)
        applyColor()
    }

    /** The colour as 0xRRGGBB. */
    fun colorRgb(): Int = hsvToRgb(hue, saturation, brightness)

    fun setRgb(rgb: Int) {
        val hsv = FloatArray(3)
        android.graphics.Color.RGBToHSV((rgb shr 16) and 0xFF, (rgb shr 8) and 0xFF, rgb and 0xFF, hsv)
        // a grey keeps the hue it had, so the hue slider does not jump
        setColor(if (hsv[1] > 0f) hsv[0] / 360f else hue, hsv[1], hsv[2])
    }

    /**
     * Moves the eyedropper to window point ([x], [y]) and reads what is shown there. The reading
     * happens off the main thread; points that arrive meanwhile replace each other.
     */
    fun pickAt(x: Float, y: Float, side: Int) {
        pendingPick = x to y
        // its loupe on a pen's tip, or clear above a finger, as the touches say it was opened
        if (picking == null) picking = PickState(x, y, null, null, lift = session?.pickLoupeLift() ?: LOUPE_LIFT_DP)
        if (pickJob?.isActive == true) return
        pickJob = viewModelScope.launch {
            while (true) {
                val (px, py) = pendingPick ?: break
                pendingPick = null
                val s = session ?: break
                val seen = withContext(Dispatchers.Default) {
                    // a fault in the core reading it (a model's picture, say) picks nothing, and goes in the log
                    val read = try {
                        s.pick(px, py, side.toUInt())
                    } catch (fault: io.github.artcraftandroid.procraft.core.InternalException) {
                        AppLog.e("pick", "reading the colour under the eyedropper failed in the core", fault)
                        null
                    }
                    read?.takeIf { it.pixels.size >= it.side.toInt() * it.side.toInt() * 4 }?.let { p ->
                        val n = p.side.toInt()
                        val bytes = p.pixels
                        val argb = IntArray(n * n) { i ->
                            (0xFF shl 24) or ((bytes[i * 4].toInt() and 0xFF) shl 16) or ((bytes[i * 4 + 1].toInt() and 0xFF) shl 8) or (bytes[i * 4 + 2].toInt() and 0xFF)
                        }
                        Bitmap.createBitmap(argb, n, n, Bitmap.Config.ARGB_8888).asImageBitmap() to p.rgb?.toInt()
                    }
                }
                val now = picking ?: break
                picking = PickState(px, py, seen?.first ?: now.image, seen?.second ?: now.rgb, lift = now.lift)
            }
        }
    }

    /** The eyedropper lets go: its colour becomes the current one. */
    fun finishPick() {
        pickNext = false
        // a quick tap ends before the colour under it has been read: it is taken once it has
        val job = pickJob
        if (job?.isActive == true) {
            viewModelScope.launch {
                job.join()
                endPick()
            }
        } else {
            endPick()
        }
    }

    private fun endPick() {
        pendingPick = null
        picking?.rgb?.let {
            val before = colorRgb()
            setRgb(it)
            // the colour it replaced is the one the colour button's hold goes back to
            colourHistory.chose(before.toUInt(), colorRgb().toUInt(), onMask)
        }
        picking = null
    }

    fun cancelPick() {
        pendingPick = null
        picking = null
    }

    /**
     * The colour button held (or the quick menu's Previous colour): the colour and the previous
     * one trade places, so holding again comes back. As there, the paint tool is the tool then and
     * the panels close.
     */
    fun previousColor() {
        val before = colourHistory.swapPrevious(colorRgb().toUInt(), onMask)?.toInt() ?: return
        setRgb(before)
        closePanels()
        if (tool != ToolKind.PAINT) select(ToolKind.PAINT)
        showDone("Previous colour")
    }

    /** The current and second colours trade places. */
    fun swapColors() {
        val current = colorRgb()
        setRgb(secondaryRgb)
        secondaryRgb = current
    }

    fun clearHistory() {
        colourHistory.clear()
        history = emptyList()
    }

    /**
     * The flattened picture as a PNG (or a JPEG on white) in the cache's exports folder, for
     * sharing; null when it could not be made.
     */
    /** What Share can write besides JPEG and PNG. */
    enum class Export(val extension: String, val mime: String) {
        PSD("psd", "image/vnd.adobe.photoshop"),
        PDF("pdf", "application/pdf"),
        TIFF("tif", "image/tiff"),
        LAYERS_PDF("pdf", "application/pdf"),
        LAYER_PNGS("png", "image/png"),
        /** A model: OBJ, its material file and its textures, zipped. */
        MODEL_OBJ("zip", "application/zip"),
        MODEL_ARTWORK("procraft", "application/octet-stream"),
        /** A model as a USDZ package. */
        MODEL_USDZ("usdz", "model/vnd.usdz+zip"),
        /** A model's texture sets, a PNG each. */
        MODEL_TEXTURES("png", "image/png"),
        /** The model as shown, as a PNG, a JPEG or a TIFF. */
        MODEL_RENDER("png", "image/png"),
        MODEL_JPEG("jpg", "image/jpeg"),
        MODEL_TIFF("tif", "image/tiff"),
        /** A plugin's artwork, its shapes kept. */
        SVG("svg", "image/svg+xml"),
    }

    /**
     * The artwork written as [kind] into the cache, to share: one file, or a PNG per layer. The
     * export card shows how far it has come (as the core tells it) and a check once made; its
     * Cancel leaves the files unshared (none returned). A failure is told.
     */
    suspend fun export(kind: Export, pdfQuality: Int = 100): List<File> =
        withExportCard("The artwork couldn't be exported.", what = kind.name) { s -> exportFiles(s, kind, pdfQuality).takeIf { it.isNotEmpty() } }.orEmpty()

    /** The file a plugin makes of the artwork's layers of a kind it adds ([e]), written into the cache to share. */
    suspend fun exportPlugin(e: io.github.artcraftandroid.procraft.core.PluginExport): File? =
        withExportCard("The artwork couldn't be exported.", what = "a plugin's ${e.extension}") { s ->
            withContext(Dispatchers.IO) {
                val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
                val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), false)
                val file = File(dir, "$base.${e.extension}")
                try {
                    s.exportPlugin(e.key, file.path)
                    file
                } catch (x: MobileException) {
                    AppLog.e(TAG, "exporting", x)
                    null
                }
            }
        }

    /**
     * Runs [work], an export by the core, with the export card showing how far it has come (as the
     * core tells it, or [progress]) and a check once made: what it made, or null if it was cancelled
     * (its result left unshared) or made nothing ([failed] is then told). Cancel stops the core's
     * export. One export at a time.
     */
    private suspend fun <T : Any> withExportCard(
        failed: String,
        what: String = "a file",
        progress: (() -> Float)? = null,
        stage: (() -> String)? = null,
        work: suspend (CanvasSession) -> T?,
    ): T? {
        val s = session ?: return null
        if (exportShown != null || timeLapseExporting) return null
        s.resetExportProgress()
        return withCard(
            failed,
            progress ?: s::exportProgress,
            { s.cancelExport() },
            what = what,
            stage = stage ?: s::exportStage,
            discard = { made -> deleteExported(made) },
        ) { work(s) }
    }

    /**
     * As [withExportCard], how far it has come told by [progress] (0..1) and where it is by [stage];
     * the card's Cancel calls [cancel] too, if given, to stop the work. The card waits on the work
     * apart from it (see [ExportRunner]): Cancel takes it away at once, and what the work still
     * makes goes to [discard]; one that makes no progress for two minutes is given up on, told.
     */
    private suspend fun <T : Any> withCard(
        failed: String,
        progress: () -> Float,
        cancel: (() -> Unit)? = null,
        what: String = "a file",
        stage: () -> String = { exportStage },
        discard: (T) -> Unit = {},
        work: suspend () -> T?,
    ): T? {
        if (exportShown != null || timeLapseExporting) return null
        if (exports.busy) {
            AppLog.i(TAG, "an export ($what) asked while the one before still ends: not begun")
            showNotice(EXPORT_STILL_ENDING, warning = true)
            return null
        }
        exportCancelled = false
        exportStops = cancel
        exportStage = ""
        exportShown = ExportShown(0f)
        try {
            val ended = exports.run(
                what,
                progress,
                stage,
                shown = { exportShown = ExportShown(it) },
                stop = {
                    exportCancelled = true
                    exportStops?.invoke()
                },
                discard = discard,
                work = work,
            ) ?: return null
            when (ended) {
                is ExportRunner.Ended.Made -> {
                    // (a Cancel as it ended: nothing shared, as asked)
                    if (exportCancelled) return null.also { discard(ended.value) }
                    AppLog.i(TAG, "the export ($what) ready to share in ${ended.ms} ms")
                    exportShown = ExportShown(1f, done = true)
                    kotlinx.coroutines.delay(EXPORT_DONE_MS)
                    return ended.value
                }
                is ExportRunner.Ended.Failed -> {
                    if (exportCancelled) return null
                    AppLog.w(TAG, "the export ($what) made nothing in ${ended.ms} ms", ended.error)
                    showNotice(failed, warning = true)
                }
                is ExportRunner.Ended.Cancelled ->
                    AppLog.i(TAG, "the export ($what) was cancelled at ${ended.stage.ifEmpty { "its start" }} after ${ended.ms} ms: its card went at once")
                is ExportRunner.Ended.Stuck -> showNotice(EXPORT_STUCK, warning = true)
            }
            return null
        } finally {
            exportStops = null
            exportShown = null
        }
    }

    /** What stops the export under way, if it can be stopped (see [withCard]). */
    @Volatile
    private var exportStops: (() -> Unit)? = null

    /** What an export made that won't be shared (cancelled, or given up on), gone from the cache. */
    private fun deleteExported(made: Any) {
        when (made) {
            is File -> made.delete()
            is List<*> -> made.forEach { (it as? File)?.delete() }
        }
    }

    private suspend fun exportFiles(s: CanvasSession, kind: Export, pdfQuality: Int): List<File> =
        withContext(Dispatchers.IO) {
            val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
            val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), false)
            val file = File(dir, "$base.${kind.extension}")
            try {
                when (kind) {
                    Export.PSD -> s.exportPsd(file.path)
                    Export.PDF -> s.exportPdf(file.path, false, pdfQuality.toUByte())
                    Export.TIFF -> s.exportTiff(file.path)
                    Export.MODEL_OBJ -> s.exportModelObj(file.path)
                    Export.MODEL_USDZ -> s.exportModelUsdz(file.path)
                    Export.MODEL_ARTWORK -> s.exportModelArtwork(artworkDir?.path ?: return@withContext emptyList(), file.path)
                    Export.MODEL_RENDER -> s.exportModelRender(file.path, false)
                    Export.MODEL_JPEG -> s.exportModelJpeg(file.path)
                    Export.MODEL_TIFF -> s.exportModelTiff(file.path)
                    Export.SVG -> s.exportSvg(file.path)
                    Export.MODEL_TEXTURES -> {
                        val folder = File(dir, base).apply { deleteRecursively(); mkdirs() }
                        return@withContext s.exportModelTextures(folder.path).map { File(it) }
                    }
                    Export.LAYERS_PDF -> s.exportPdf(file.path, true, pdfQuality.toUByte())
                    Export.LAYER_PNGS -> {
                        val folder = File(dir, base).apply { deleteRecursively(); mkdirs() }
                        return@withContext s.exportLayerPngs(folder.path).map { File(it) }
                    }
                }
                listOf(file)
            } catch (e: MobileException) {
                if (!exportCancelled) AppLog.e(TAG, "exporting", e)
                emptyList()
            }
        }

    /** The model's turntable being set up to share (Share Image > Animated ...), if it is. */
    var modelAnimatedExport by mutableStateOf<Animated?>(null)

    /** How the model's turntable goes, and its size: 720p, 1080p, 4K or Square (kept while the app runs). */
    var turntable by mutableStateOf(io.github.artcraftandroid.procraft.core.Turntable(swing = false, seconds = 2f, zoom = 0.5f, ease = 1f, environment = true))
    var turntableSize by mutableStateOf(0)

    /** The turntable's picture size for [turntableSize]: video's 16:9 sizes across, or a square. */
    fun turntablePixels(): Pair<Int, Int> = TURNTABLE_SIZES.getOrElse(turntableSize) { TURNTABLE_SIZES[0] }

    /** The turntable's frames, each [side] square, [fps] a second, for the preview. */
    suspend fun turntablePreview(side: Int, fps: Int): List<Bitmap> {
        val s = session ?: return emptyList()
        val t = turntable
        return withContext(Dispatchers.Default) {
            val count = (t.seconds * fps).roundToInt().coerceAtLeast(1)
            (0 until count).mapNotNull { i ->
                val p = s.modelTurntablePicture(i.toUInt(), count.toUInt(), t, side.toUInt(), side.toUInt(), false) ?: return@mapNotNull null
                Bitmap.createBitmap(p.width.toInt(), p.height.toInt(), Bitmap.Config.ARGB_8888).apply { copyPixelsFromBuffer(ByteBuffer.wrap(p.rgba)) }
            }
        }
    }

    /** [exportModelAnimation] with the export card, how far it has come shown; Cancel stops a video. */
    suspend fun shareModelAnimation(format: Animated): File? {
        val s = session ?: return null
        s.resetExportProgress()
        videoDone = 0f
        return withCard(
            "The animation could not be exported.",
            { if (format.video) videoDone else s.exportProgress() },
            { s.cancelExport() },
            what = "turntable ${format.name}",
            stage = { if (format.video) "making the video (${(videoDone * 100).toInt()}%)" else s.exportStage() },
            discard = { it.delete() },
        ) {
            exportModelAnimation(format) { exportCancelled }
        }
    }

    /** How far a video being made for the export card has come (its frames written, 0..1). */
    @Volatile private var videoDone = 0f

    /** The model's turntable written as [format] into the cache, to share; null if it can't be made (or [cancelled] said to stop). */
    suspend fun exportModelAnimation(format: Animated, cancelled: () -> Boolean = { false }): File? {
        val s = session ?: return null
        val t = turntable
        val (w, h) = turntablePixels()
        return withContext(Dispatchers.IO) {
            val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
            val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), false)
            val file = File(dir, "$base.${format.extension}")
            try {
                when (format) {
                    Animated.GIF -> s.exportModelGif(file.path, t, w.toUInt(), h.toUInt(), TURNTABLE_FPS.toFloat())
                    Animated.PNG -> s.exportModelApng(file.path, t, w.toUInt(), h.toUInt(), TURNTABLE_FPS.toFloat())
                    Animated.MP4, Animated.HEVC -> {
                        val mime = if (format == Animated.HEVC) android.media.MediaFormat.MIMETYPE_VIDEO_HEVC else android.media.MediaFormat.MIMETYPE_VIDEO_AVC
                        val (vw, vh) = VideoWriter.fit(w, h, maxOf(w, h), mime) ?: return@withContext null
                        val count = (t.seconds * TURNTABLE_FPS).roundToInt().coerceAtLeast(1)
                        val ok = VideoWriter.write(file, vw, vh, TURNTABLE_FPS.toFloat(), count, mime) { i, pixels ->
                            if (cancelled()) return@write false
                            videoDone = i.toFloat() / count
                            val p = s.modelTurntablePicture(i.toUInt(), count.toUInt(), t, vw.toUInt(), vh.toUInt(), true) ?: return@write false
                            // already ARGB, little-endian
                            ByteBuffer.wrap(p.rgba).order(java.nio.ByteOrder.LITTLE_ENDIAN).asIntBuffer().get(pixels, 0, vw * vh)
                            true
                        }
                        if (!ok) return@withContext null
                    }
                }
                file
            } catch (e: MobileException) {
                AppLog.e(TAG, "exporting the turntable", e)
                null
            }
        }
    }

    /** The layers as an animation, a frame each: the formats, by name, extension and type. */
    enum class Animated(val title: String, val extension: String, val mime: String) {
        GIF("Animated GIF", "gif", "image/gif"),
        PNG("Animated PNG", "png", "image/png"),
        MP4("Animated MP4", "mp4", "video/mp4"),
        HEVC("Animated HEVC", "mp4", "video/mp4"),
        ;

        /** Made by the system's encoder a frame at a time (its progress counted here), not by the core. */
        val video get() = this == MP4 || this == HEVC
    }

    /** The animated export being set up, if any. */
    var animatedExport by mutableStateOf<Animated?>(null)

    /** The artwork was opened from the gallery's Share only for [animatedExport]: closing it goes back. */
    private var exportingFromGallery = false

    /** Ends the animated export; an artwork opened for it from the gallery is closed again. */
    fun endAnimatedExport() {
        animatedExport = null
        if (exportingFromGallery) {
            exportingFromGallery = false
            closeArtwork()
        }
    }

    fun animationFrameCount(): Int = session?.animationFrameCount()?.toInt() ?: 0

    /** Frame [index] fitted to [side] pixels, without the background if [transparent]. */
    fun animationFrame(index: Int, side: Int, transparent: Boolean): Bitmap? {
        val t = session?.animationFrame(index.toUInt(), transparent, side.coerceAtLeast(1).toUInt()) ?: return null
        val w = t.width.toInt()
        val h = t.height.toInt()
        val argb = IntArray(w * h) { i ->
            val o = i * 4
            ((t.rgba[o + 3].toInt() and 255) shl 24) or ((t.rgba[o].toInt() and 255) shl 16) or ((t.rgba[o + 1].toInt() and 255) shl 8) or (t.rgba[o + 2].toInt() and 255)
        }
        return Bitmap.createBitmap(argb, w, h, Bitmap.Config.ARGB_8888)
    }

    /** The artwork's name, or the name an unnamed one shows. */
    fun artworkTitle(): String = session?.name()?.trim()?.takeIf { it.isNotEmpty() } ?: "Untitled Artwork"

    /** One animation export at a time: they write the same file. */
    private val animationExports = Mutex()

    /** The artwork's own frame rate, which an animated export starts at: Animation Assist's, else 15. */
    fun artworkFps(): Float = (session?.animationSettings()?.fps?.toInt() ?: ANIMATION_FPS).toFloat()

    /**
     * The animation written as [format] into the cache, to share, [fps] frames a second: Web Ready
     * fits 480 pixels, else the canvas size (a video as large as the encoder takes, up to 4096).
     */
    suspend fun exportAnimation(
        format: Animated,
        webReady: Boolean,
        dither: Boolean,
        perFramePalette: Boolean,
        transparent: Boolean,
        fps: Float,
        cancelled: () -> Boolean = { false },
    ): File? {
        val s = session ?: return null
        return animationExports.withLock { withContext(Dispatchers.IO) {
            val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
            val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), false)
            val file = File(dir, "$base.${format.extension}")
            val side = if (webReady) WEB_READY_SIDE else 0
            try {
                when (format) {
                    Animated.GIF -> s.exportGif(file.path, side.toUInt(), fps, dither, perFramePalette, transparent)
                    Animated.PNG -> s.exportApng(file.path, side.toUInt(), fps, transparent)
                    Animated.MP4, Animated.HEVC -> {
                        val mime = if (format == Animated.HEVC) android.media.MediaFormat.MIMETYPE_VIDEO_HEVC else android.media.MediaFormat.MIMETYPE_VIDEO_AVC
                        val (cw, ch) = canvasSize()
                        val (w, h) = VideoWriter.fit(cw, ch, if (webReady) WEB_READY_SIDE else MAX_VIDEO_SIDE, mime) ?: return@withContext null
                        val frame = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                        val paint = android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)
                        val ok = try {
                            val order = s.animationPlayOrder()
                            VideoWriter.write(file, w, h, fps, order.size, mime) { i, pixels ->
                                if (cancelled()) return@write false
                                videoDone = i.toFloat() / order.size
                                val picture = animationFrame(order[i].toInt(), maxOf(w, h), false) ?: return@write false
                                android.graphics.Canvas(frame).drawBitmap(picture, null, android.graphics.Rect(0, 0, w, h), paint)
                                picture.recycle()
                                frame.getPixels(pixels, 0, w, 0, 0, w, h)
                                true
                            }
                        } finally {
                            frame.recycle()
                        }
                        if (!ok) return@withContext null
                    }
                }
                file
            } catch (e: MobileException) {
                if (!exportCancelled) AppLog.e(TAG, "exporting an animation", e)
                null
            }
        } }
    }

    /** [exportAnimation] with the export card (as every export has), how far it has come shown; Cancel stops a video. */
    suspend fun shareAnimation(format: Animated, webReady: Boolean, dither: Boolean, perFramePalette: Boolean, transparent: Boolean, fps: Float): File? {
        val s = session ?: return null
        s.resetExportProgress()
        videoDone = 0f
        return withCard(
            "The animation could not be exported.",
            { if (format.video) videoDone else s.exportProgress() },
            { s.cancelExport() },
            what = "animated ${format.name}",
            stage = { if (format.video) "making the video (${(videoDone * 100).toInt()}%)" else s.exportStage() },
            discard = { it.delete() },
        ) {
            exportAnimation(format, webReady, dither, perFramePalette, transparent, fps) { exportCancelled }
        }
    }

    /** The flattened picture as a JPEG or PNG in the cache, to share, with the export card. */
    suspend fun exportImage(jpeg: Boolean): File? = withExportCard("The picture couldn't be exported.", what = if (jpeg) "JPEG" else "PNG") { s ->
        withContext(Dispatchers.IO) {
            val dir = File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }
            val base = io.github.artcraftandroid.procraft.core.exportFileName(s.name(), false)
            val file = File(dir, if (jpeg) "$base.jpg" else "$base.png")
            try {
                if (jpeg) s.exportJpeg(file.path) else s.exportPng(file.path)
            } catch (e: MobileException) {
                if (!exportCancelled) AppLog.e(TAG, "exporting", e)
                return@withContext null
            }
            file
        }
    }

    // ---- palettes ----

    /** The palettes as the core keeps them now. */
    private fun refreshPalettes() {
        palettes = paletteStore.list().map { p -> Palette(p.name, p.colors.map { it?.toInt() }) }
        // a change that couldn't be written out (the storage full, say) told, once until one is
        if (paletteStore.takeFailure() != null) message = "The palettes couldn't be kept."
        defaultPalette = paletteStore.defaultPalette().toInt()
    }

    fun addPalette() {
        paletteStore.add()
        refreshPalettes()
    }

    /** Our example palettes back, those missing added at the end. */
    fun restoreExamplePalettes() {
        paletteStore.restoreExamples()
        refreshPalettes()
    }

    /**
     * A palette of the colours in the picture at [uri], by hue, added at the end: a picture of few
     * colours gives exactly its own (the shared core's palette.rs).
     */
    fun paletteFromImage(uri: android.net.Uri) {
        val resolver = getApplication<Application>().contentResolver
        viewModelScope.launch {
            val added = withContext(Dispatchers.IO) {
                runCatching {
                    val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
                    resolver.openInputStream(uri)?.use { android.graphics.BitmapFactory.decodeStream(it, null, bounds) }
                    // read whole, its colours as they are (read small, neighbouring colours were
                    // skipped or, a JPEG, blended), in sRGB
                    val options = android.graphics.BitmapFactory.Options().apply {
                        inSampleSize = io.github.artcraftandroid.procraft.gallery.paletteSampleSize(bounds.outWidth, bounds.outHeight)
                        inPreferredConfig = Bitmap.Config.ARGB_8888
                        inPreferredColorSpace = android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB)
                    }
                    val bitmap = resolver.openInputStream(uri)?.use { android.graphics.BitmapFactory.decodeStream(it, null, options) }
                        ?: return@runCatching false
                    try {
                        paletteStore.addFromArgb(io.github.artcraftandroid.procraft.gallery.paletteArgb(bitmap))
                    } finally {
                        bitmap.recycle()
                    }
                }.getOrNull() == true
            }
            if (!added) {
                message = "This picture can't be read."
                return@launch
            }
            refreshPalettes()
        }
    }

    /**
     * Reads a palette file at [uri] (ours, or another program's colour swatch or swatch exchange
     * file) into a new palette at the end; false if it isn't one.
     */
    suspend fun importSwatches(uri: android.net.Uri): Boolean {
        val resolver = getApplication<Application>().contentResolver
        val added = withContext(Dispatchers.IO) {
            runCatching {
                val bytes = resolver.openInputStream(uri)?.use { it.readBytes() } ?: return@runCatching false
                paletteStore.importFile(bytes, fileName(uri))
            }.getOrNull() == true
        }
        if (added) refreshPalettes()
        return added
    }

    /** The name of the file at [uri], if its provider says. */
    private fun fileName(uri: android.net.Uri): String? = runCatching {
        getApplication<Application>().contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    }.getOrNull()

    /** Palette [i] as a swatches file in the cache, to share. */
    suspend fun paletteFile(i: Int): File? {
        val p = palettes.getOrNull(i) ?: return null
        return withContext(Dispatchers.IO) {
            runCatching {
                val bytes = paletteStore.swatchesFile(i.toUInt()) ?: return@runCatching null
                val base = p.name.filter { it.isLetterOrDigit() || it in " _-" }.trim().ifEmpty { "Palette" }
                File(File(getApplication<Application>().cacheDir, "exports").apply { mkdirs() }, "$base.swatches").also { it.writeBytes(bytes) }
            }.onFailure { AppLog.e(TAG, "sharing a palette", it) }.getOrNull()
        }
    }

    fun renamePalette(i: Int, name: String) {
        paletteStore.rename(i.toUInt(), name)
        refreshPalettes()
    }

    fun duplicatePalette(i: Int) {
        paletteStore.duplicate(i.toUInt())
        refreshPalettes()
    }

    fun deletePalette(i: Int) {
        paletteStore.delete(i.toUInt())
        refreshPalettes()
    }

    fun chooseDefaultPalette(i: Int) {
        paletteStore.chooseDefault(i.toUInt())
        refreshPalettes()
    }

    /** Puts [rgb] in a palette's [slot], or empties it when null. */
    fun setSwatch(i: Int, slot: Int, rgb: Int?) {
        paletteStore.setSwatch(i.toUInt(), slot.toUInt(), rgb?.toUInt())
        refreshPalettes()
    }

    private fun applyColor() {
        val c = colorRgb()
        val (r, g, b) = Triple(((c shr 16) and 0xFF) / 255f, ((c shr 8) and 0xFF) / 255f, (c and 0xFF) / 255f)
        session?.setColor(r, g, b)
        // editing text, the letters chosen take it (and what is typed next): drawn again
        if (textInfo != null) session?.let { s ->
            s.editingText()?.let(s::layerText)?.let { now ->
                if (now != textInfo) {
                    textInfo = now
                    renderText()
                }
            }
        }
        if (colorNames) nameColorSoon()
        // recoloring, the area under the reticle takes the new colour
        val s = session
        if (recoloring && s != null) pourLater("colour") { s.recolorColour(r, g, b) }
        keepColour()
    }

    private var naming: kotlinx.coroutines.Job? = null
    private var namedAt = 0L

    /**
     * Names the colour in a message as it changes (Color Description Notifications): at once, or,
     * while it keeps changing, the latest colour at most every [COLOR_NAME_GAP_MS].
     */
    private fun nameColorSoon() {
        naming?.cancel()
        val wait = (namedAt + COLOR_NAME_GAP_MS - android.os.SystemClock.uptimeMillis()).coerceAtLeast(0L)
        naming = viewModelScope.launch {
            kotlinx.coroutines.delay(wait)
            namedAt = android.os.SystemClock.uptimeMillis()
            message = io.github.artcraftandroid.procraft.ui.colourName(colorRgb())
        }
    }

    /** A click for an action done, with Feedback Sounds on. */
    fun feedback() {
        if (!feedbackSounds) return
        getApplication<Application>().getSystemService(android.media.AudioManager::class.java)
            ?.playSoundEffect(android.media.AudioManager.FX_KEY_CLICK)
    }

    /** The library's brush swiped open to its buttons ("set-index"), if one is. */
    var swipedBrush by mutableStateOf<String?>(null)

    fun toggle(p: Panel) {
        // with a brush swiped open, its button only closes the swipe
        if (p == Panel.BRUSHES && panel == Panel.BRUSHES && swipedBrush != null) {
            swipedBrush = null
            return
        }
        feedback()
        switchModes(ModeButton.Panel(p == Panel.COLOR))
        // the colour button with the panel floating hidden: it shows again
        if (p == Panel.COLOR && floatingColorsAt != null && layoutLook.on && panelLayout.isHidden(io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS)) {
            hidePiece(io.github.artcraftandroid.procraft.core.LayoutPiece.COLOURS, false)
            return
        }
        // the colour button with the panel floating: it goes back in its place
        if (p == Panel.COLOR && floatingColorsAt != null) {
            closeColours()
            panel = Panel.NONE
        }
        // a panel's button with its window hidden shows the window again
        val piece = floatingPieceOf(p)
        if (piece != null && panelLayout.mayFloat(piece) && panelLayout.isOpen(piece) && panelLayout.isHidden(piece)) {
            hidePiece(piece, false)
            return
        }
        // as do the Layers and the brush library's buttons with theirs floating, and the others' with theirs
        if (piece != null && shownPiece(piece) != null) {
            closePiece(piece)
            panel = Panel.NONE
        }
        panel = if (panel == p) Panel.NONE else p
        if (layersShown) refreshThumbnails()
        if (p == Panel.BRUSHES && panel == Panel.BRUSHES) libraryOpens()
    }

    /**
     * The brush library opens, from its tool's button, a gesture or the QuickMenu alike: on the current brush's set,
     * or on the Recent set if it was shown (read again), not on a set tapped last time that the brush didn't come from.
     */
    private fun libraryOpens() {
        if (shownSet != RECENT_SET) currentBrush?.let { shownSet = it.set.toInt() }
        readRecentBrushes()
    }

    /** The modes open now, as the core's [modeSwitch] takes them. */
    private fun openModes() = Modes(
        quickshape = quickShape != null,
        filling = dropBand == DropBand.FILLING,
        recolor = recoloring,
        layerOpacity = opacityLayer != null,
        transform = transforming,
        selection = selecting,
        adjustment = adjustment != null,
    )

    /** [button] pressed: the modes it leaves behind end first (keeping what they made), as the core says; true if it goes on to do what it does. */
    private fun switchModes(button: ModeButton): Boolean {
        val open = openModes()
        val change = modeSwitch(button, open)
        val end = change.end
        // the selection button closing the selection tool lets go of the selection too (with Color Fill, the fill as it closes does)
        if (modeSwitchDeselects(button, open, colorFill)) clearSelection()
        if (end.quickshape) endQuickShape()
        if (end.filling) endDropBand()
        if (end.recolor) endRecolor()
        if (end.layerOpacity) endLayerOpacity()
        if (end.transform) endTransform(true)
        if (end.selection) closeSelecting()
        if (end.adjustment) endAdjustment(true)
        return change.goesOn
    }

    fun closePanels() {
        panel = Panel.NONE
        swipedBrush = null
    }

    /** A tap outside the open panel closes it; with a brush swiped open, only the swipe. */
    fun tapOutsidePanel() {
        if (panel == Panel.BRUSHES && swipedBrush != null) swipedBrush = null else closePanels()
    }

    /** Closes the open panel by fading it away, as picking something that takes the screen does. */
    fun fadePanels() {
        if (panel != Panel.NONE) panelFading = true
        panel = Panel.NONE
    }

    fun undo() {
        // a dropped colour's fill still being made is undone once it is (the main thread not held)
        if (drops.pending > 0) return drops.afterFills { undo() }
        feedback()
        // a finished text's step goes back to editing that text first, as a step of its own
        if (textInfo == null && !transforming) session?.textUndoLayer()?.let { if (resumeText(it)) return }
        // editing text, a change to its box's width goes back a step at a time, still editing
        if (textInfo != null && stepTextBox(undo = true)) return
        // undoing while editing text otherwise undoes the whole edit
        if (textInfo != null) {
            textInfo = null
            textStyleOpen = false
        }
        if (transforming) {
            transformBox = session?.transformApply(TransformAction.UNDO) ?: transformBox
            return
        }
        // recoloring, the core takes the fill under the reticle back first (after the fills queued)
        val could = canUndo
        val name = session?.let { s -> if (recoloring) pourNow { s.undo() } else s.undo() }
        if (could || name != null) session?.stepNotice(true, name)?.let { showNotice(it) }
        // a freehand selection being drawn: the core took its last stretch or point back; a kept
        // selection deleted comes back
        if (selecting) freehandChanged()
        followSavedSelections()
        followQuickShape()
        // a model's tile chosen before comes back, with its channel's colour
        if (modelOpen) {
            followModelChannel()
            readMeshes()
        }
        // cloning, the core put the source back where it was before the stroke; Liquify undone
        // past its first step closes, and the step that kept its work undone opens it again
        followAdjustmentStep()
        refresh()
        // the thumbnails of the layers it put back (only those) read again
        if (layersShown) refreshThumbnails()
        refreshModelThumbnails()
    }

    /** After an undo or redo: the adjustment open as the core has it (Liquify may open or close). */
    private fun followAdjustmentStep() {
        val was = adjustment
        if (was == null && session?.adjustmentShown()?.adjustment == null) return
        readAdjust()
        if (adjustment == null) {
            liquifyRingAt = null
            adjustMenuAt = null
        } else if (was == null) {
            // opened again: its own bar, nothing else over it
            panel = Panel.NONE
            adjustModesOpen = false
            liquifyPopup = 0
        }
    }

    /**
     * A passing message under the top bar (what undo and redo did, and the like); [id] tells
     * repeats apart; a [warning] stays longer.
     */
    data class Notice(val text: String, val id: Long, val warning: Boolean = false)

    var notice by mutableStateOf<Notice?>(null)
        private set

    private var notices = 0L

    /**
     * Shows [text] in the band under the top bar, in place of any message there; a [warning] stays longer. Of [kind]: one
     * of something gone wrong always shows, one of something done unless a plugin hides it.
     */
    fun showNotice(text: String, warning: Boolean = false, kind: io.github.artcraftandroid.procraft.core.NoticeKind = io.github.artcraftandroid.procraft.core.NoticeKind.PROBLEM) {
        if (kind != io.github.artcraftandroid.procraft.core.NoticeKind.PROBLEM && kind !in io.github.artcraftandroid.procraft.ui.Pc.noticesShown) return
        notice = Notice(text, ++notices, warning)
    }

    /** Shows [text], the notice of something done (copied, cleared, applied, switched on), unless a plugin hides those. */
    fun showDone(text: String, warning: Boolean = false) = showNotice(text, warning, io.github.artcraftandroid.procraft.core.NoticeKind.DONE)

    /** The message under the top bar has gone. */
    fun noticeGone(n: Notice) {
        if (notice == n) notice = null
    }

    fun redo() {
        if (drops.pending > 0) return drops.afterFills { redo() }
        feedback()
        if (transforming) return
        if (textInfo != null && stepTextBox(undo = false)) return
        // text being edited is kept first
        val editing = textInfo != null
        textInfo = null
        textStyleOpen = false
        val could = canRedo
        // a text edit redone is edited again
        val text = if (!editing) session?.textRedoLayer() else null
        // recoloring, the core steps the open fill aside and makes it again over what comes back
        val name = session?.let { s -> if (recoloring) pourNow { s.redo() } else s.redo() }
        if (could) session?.stepNotice(false, name)?.let { showNotice(it) }
        if (selecting) freehandChanged()
        followSavedSelections()
        followQuickShape()
        if (modelOpen) followModelChannel()
        refresh()
        if (layersShown) refreshThumbnails()
        refreshModelThumbnails()
        followAdjustmentStep()
        text?.let { resumeText(it) }
    }

    // ---- adjustments: the shared core keeps the one open and its values (crates/core adjusting.rs); these show them ----

    /** The adjustment's values as the core has them now. */
    private fun readAdjust() {
        val a = session?.adjustmentShown() ?: return
        adjustment = a.adjustment
        pluginFilter = a.plugin
        adjustAmount = a.amount
        adjustPencil = a.pencil
        hue50 = a.hsb.getOrElse(0) { 0.5f }
        saturation50 = a.hsb.getOrElse(1) { 0.5f }
        brightness50 = a.hsb.getOrElse(2) { 0.5f }
        balanceTone = a.balanceTone.toInt()
        balance = a.balance
        curveChannel = a.curveChannel.toInt()
        curveChannels = a.curveChannels.toInt()
        curves = a.curves.map { c -> List(c.size / 2) { Offset(c[it * 2], c[it * 2 + 1]) } }
        gradientIndex = a.gradient.toInt()
        noiseKind = a.noiseKind
        noiseScale = a.noise.getOrElse(0) { 0f }
        noiseOctaves = a.noise.getOrElse(1) { 0f }
        noiseTurbulence = a.noise.getOrElse(2) { 0.7f }
        noiseMulti = a.noiseMulti
        noiseAdded = a.noiseAdded
        bloomTransition = a.bloom.getOrElse(0) { 1f }
        bloomSize = a.bloom.getOrElse(1) { 0.3f }
        bloomBurn = a.bloom.getOrElse(2) { 0.35f }
        halftoneKind = a.halftoneKind
        chromaKind = a.chromaKind
        chromaValues = chromaValues + (a.chromaKind to a.chroma)
        glitchKind = a.glitchKind
        glitchValues = glitchValues + (a.glitchKind to a.glitch)
        liquifyKind = a.liquifyKind
        liquifySize = a.liquify.getOrElse(0) { 0.5f }
        liquifyPressure = a.liquify.getOrElse(1) { 1f }
        liquifyDistortion = a.liquify.getOrElse(2) { 0f }
        liquifyMomentum = a.liquify.getOrElse(3) { 0.8f }
        liquifyAmount = a.liquifyAmount
        liquified = a.liquified
        clonePuck = a.clonePuck?.let { windowToCanvas(Offset(it[0], it[1])) }
        perspectiveKind = a.perspectiveKind
        perspectivePuck = a.perspectivePuck?.takeIf { it.size == 4 }?.let { p ->
            val origin = windowToCanvas(Offset(p[0], p[1]))
            val ahead = windowToCanvas(Offset(p[2], p[3]))
            if (origin != null && ahead != null) origin to ahead else null
        }
    }

    /** Opens adjustment [a] on the current layer (keeping one already open). */
    fun startAdjustment(a: Adjustment) {
        val s = session ?: return
        if (!currentTakesChanges(adjustment = a)) return
        switchModes(ModeButton.Adjustment)
        // the list fades away rather than going at once
        if (panel == Panel.ADJUSTMENTS) panelFading = true
        panel = Panel.NONE
        if (!s.adjustmentStart(a)) return
        adjustModesOpen = false
        liquifyPopup = 0
        readAdjust()
        // cloning paints with the brush: its sliders show
        if (a == Adjustment.CLONE) readSliders()
    }

    /**
     * Opens the plugin's filter [filter] on the current layer. The core saves the artwork ahead of the
     * session's first one and compiles it, which isn't for the main thread.
     */
    fun startPluginFilter(filter: io.github.artcraftandroid.procraft.core.PluginInfo) {
        val s = session ?: return
        if (!currentTakesChanges()) return
        switchModes(ModeButton.Adjustment)
        if (panel == Panel.ADJUSTMENTS) panelFading = true
        panel = Panel.NONE
        val dir = artworkDir?.path
        viewModelScope.launch {
            val why = withContext(Dispatchers.IO) { s.pluginFilterStart(plugins, filter.id, dir) }
            if (why != null) showNotice(why, warning = true)
            adjustModesOpen = false
            liquifyPopup = 0
            readAdjust()
            refresh()
            // stopped already: no panel comes up to look for that
            if (adjustment == null) s.takeFailure()?.let { showNotice(it, warning = true) }
        }
    }

    fun setPluginFilterSlider(key: String, value: Float) {
        session?.pluginFilterSlider(key, value, false)
        readAdjust()
    }

    /** The finger left the slider [key]: a filter too slow to follow it redraws now. */
    fun letGoPluginFilter(key: String) {
        val slider = pluginFilter?.controls?.firstNotNullOfOrNull { (it as? io.github.artcraftandroid.procraft.core.PluginControl.Slider)?.control?.takeIf { s -> s.key == key } }
        if (slider != null) session?.pluginFilterSlider(key, slider.value, true)
    }

    fun setPluginFilterSwitch(key: String, on: Boolean) {
        session?.pluginFilterSwitch(key, on)
        readAdjust()
    }

    /** A filter that stopped was closed by the core, which says why. */
    fun checkPluginFilter() {
        val s = session ?: return
        if (adjustment != Adjustment.PLUGIN || s.adjustmentShown().adjustment != null) return
        s.takeFailure()?.let { showNotice(it, warning = true) }
        adjustMenuAt = null
        readAdjust()
        refresh()
    }

    /** Ends the adjustment: [commit] keeps it as one undo step, otherwise the layer goes back. */
    fun endAdjustment(commit: Boolean) {
        liquifyRingAt = null
        if (adjustment == null) return
        // a gradient being edited is kept as it is
        if (gradientEditing != null) endGradientEdit()
        adjustMenuAt = null
        val painted = adjustPencil
        session?.adjustmentEnd(commit)
        if (commit) showDone("Adjustment applied")
        adjustModesOpen = false
        readAdjust()
        adjustment = null
        clonePuck = null
        perspectivePuck = null
        if (painted) readSliders()
        refresh()
        if (layersShown) refreshThumbnails()
    }

    /**
     * Layer or Pencil: painting the adjustment on starts it at its own amount, and only where the
     * brush goes shows it; back to the layer starts it again.
     */
    fun chooseAdjustMode(pencil: Boolean) {
        val a = adjustment ?: return
        adjustModesOpen = false
        if (pencil == adjustPencil || !a.paintable) return
        if (!pencil) {
            resetAdjustment()
            return
        }
        session?.adjustmentPencil(true)
        readAdjust()
        readSliders()
    }

    /** The canvas's (shared) touches changed the adjustment: its values shown as they are now. */
    fun adjustTouched() {
        adjustModesOpen = false
        readAdjust()
    }

    /** Cloning, the source as the core has it while the brush paints. */
    fun followClonePuck() {
        clonePuck = session?.adjustmentShown()?.clonePuck?.let { windowToCanvas(Offset(it[0], it[1])) }
    }

    fun chooseBalanceTone(tone: Int) {
        session?.adjustmentBalanceTone(tone.coerceIn(0, 2).toUInt())
        readAdjust()
    }

    /** Slider [k] (red, green, blue) of the tone shown moved to [value] (0..1). */
    fun setBalance(k: Int, value: Float) {
        session?.adjustmentBalance(k.coerceIn(0, 2).toUInt(), value)
        readAdjust()
    }

    fun chooseCurveChannel(channel: Int) {
        session?.adjustmentCurveChannel(curveChannelChosen(channel, curveChannels).toUInt())
        readAdjust()
    }

    /** Adds a point to the channel shown; returns its index. */
    fun addCurvePoint(p: Offset): Int {
        val i = session?.adjustmentCurveAdd(p.x, p.y)?.toInt() ?: -1
        readAdjust()
        return i
    }

    /** Moves point [index] of the channel shown to [p], kept between its neighbours; returns its index. */
    fun moveCurvePoint(index: Int, p: Offset): Int {
        if (index >= 0) session?.adjustmentCurveMove(index.toUInt(), p.x, p.y)
        readAdjust()
        return index
    }

    /** Takes point [index] off the channel shown (the curve keeps two at least). */
    fun deleteCurvePoint(index: Int) {
        if (index >= 0) session?.adjustmentCurveDelete(index.toUInt())
        readAdjust()
    }

    /** The curve of [channel] as points to draw (x, height). */
    fun curveShape(channel: Int): List<Offset> {
        val heights = session?.adjustmentCurveShape(channel.coerceIn(0, 3).toUInt()) ?: return emptyList()
        return heights.mapIndexed { i, h -> Offset(i / 255f, h) }
    }

    fun chooseGradient(i: Int) {
        gradientIndex = i.coerceIn(0, gradients.size - 1)
        applyGradient()
    }

    /** A new gradient, black to white, just after the chosen one: chosen and opened to edit. */
    fun newGradient() {
        val at = gradientLibrary.addAfter(gradientIndex.toUInt()).toInt()
        gradients = readGradients()
        gradientIndex = at
        gradientEditing = at
        applyGradient()
    }

    /** Opens gradient [i] (chosen) to edit. */
    fun editGradient(i: Int) {
        chooseGradient(i)
        gradientEditing = gradientIndex
    }

    /** Done editing (each change was kept as it was made). */
    fun endGradientEdit() {
        gradientEditing = null
    }

    fun deleteGradient(i: Int) {
        if (gradients.size <= 1 || i !in gradients.indices) return
        gradientLibrary.delete(i.toUInt())
        gradients = readGradients()
        if (gradientIndex > i || gradientIndex >= gradients.size) gradientIndex = (gradientIndex - 1).coerceAtLeast(0)
        applyGradient()
    }

    /** A copy of gradient [i] just after it, chosen. */
    fun duplicateGradient(i: Int) {
        if (i !in gradients.indices) return
        gradientIndex = gradientLibrary.duplicate(i.toUInt()).toInt()
        gradients = readGradients()
        applyGradient()
    }

    /** The gradient being edited changed by [f] (in the shared library), and mapped by again. */
    private fun changeEdited(f: (UInt) -> Unit) {
        val i = gradientEditing ?: return
        if (i !in gradients.indices) return
        f(i.toUInt())
        gradients = readGradients()
        applyGradient()
    }

    fun renameGradient(name: String) = changeEdited { gradientLibrary.rename(it, name) }

    /** A stop at [position] (0..1), coloured as the gradient was there; returns its index. */
    fun addGradientStop(position: Float): Int {
        var stop = -1
        changeEdited { stop = gradientLibrary.addStop(it, position).toInt() }
        return stop
    }

    fun moveGradientStop(i: Int, position: Float) = changeEdited { gradientLibrary.moveStop(it, i.toUInt(), position) }

    fun setGradientStopColor(i: Int, rgb: Int) = changeEdited { gradientLibrary.setStopColour(it, i.toUInt(), (rgb and 0xFFFFFF).toUInt()) }

    /** Takes a stop out; a gradient keeps two. */
    fun deleteGradientStop(i: Int) = changeEdited { gradientLibrary.deleteStop(it, i.toUInt()) }

    // noise, bloom, halftone and chromatic aberration's toolbars

    fun chooseNoiseKind(kind: NoiseKind) {
        session?.adjustmentNoiseKind(kind)
        readAdjust()
    }

    /** Noise's slider [index] (scale, octaves, turbulence) moved to [value]. */
    fun setNoiseValue(index: Int, value: Float) {
        session?.adjustmentNoiseValue(index.coerceIn(0, 2).toUInt(), value)
        readAdjust()
    }

    fun chooseNoiseMulti(multi: Boolean) {
        session?.adjustmentNoiseWays(multi, noiseAdded)
        readAdjust()
    }

    fun toggleNoiseAdded() {
        session?.adjustmentNoiseWays(noiseMulti, !noiseAdded)
        readAdjust()
    }

    /** Bloom's slider [index] (transition, size, burn) moved to [value]. */
    fun setBloomValue(index: Int, value: Float) {
        session?.adjustmentBloomValue(index.coerceIn(0, 2).toUInt(), value)
        readAdjust()
    }

    fun chooseHalftoneKind(kind: HalftoneKind) {
        session?.adjustmentHalftoneKind(kind)
        readAdjust()
    }

    fun chooseChromaKind(kind: ChromaticKind) {
        session?.adjustmentChromaKind(kind)
        readAdjust()
    }

    /** Perspective blur all round its puck, or only towards its arrow. */
    fun choosePerspectiveKind(kind: PerspectiveKind) {
        session?.adjustmentPerspectiveKind(kind)
        readAdjust()
    }

    /** Chromatic aberration's slider [index] of the kind shown moved to [value]. */
    fun setChromaValue(index: Int, value: Float) {
        if (index < 0) return
        session?.adjustmentChromaValue(index.toUInt(), value)
        readAdjust()
    }

    fun chooseGlitchKind(kind: GlitchKind) {
        session?.adjustmentGlitchKind(kind)
        readAdjust()
    }

    /** Slider [index] of the glitch kind shown moved to [value] (0..1, or −1..1 for diverge's shifts). */
    fun setGlitchValue(index: Int, value: Float) {
        if (index < 0) return
        session?.adjustmentGlitchValue(index.toUInt(), value)
        readAdjust()
    }

    /** Gradient Map maps by the gradient chosen (also after the library changed). */
    private fun applyGradient() {
        session?.adjustmentGradient(gradientIndex.toUInt())
    }

    // the menu a tap on the canvas opens during an adjustment

    /** Keeps what the adjustment did as one undo step and starts it again from there. */
    fun applyAdjustment() {
        if (adjustment == null) return
        adjustMenuAt = null
        session?.adjustmentApply()
        showDone("Adjustment applied")
        readAdjust()
        refresh()
        if (layersShown) refreshThumbnails()
    }

    /** Takes back the adjustment's changes, or with none, the last one kept. */
    fun undoAdjustment() {
        if (adjustment == null) return
        session?.adjustmentUndo()
        readAdjust()
        refresh()
        if (layersShown) refreshThumbnails()
    }

    fun previewAdjustment(held: Boolean) {
        session?.adjustmentPreview(held)
    }

    fun cancelAdjustment() = endAdjustment(false)

    /** Every value back to where the adjustment started. */
    fun resetAdjustment() {
        if (adjustment == null) return
        val painted = adjustPencil
        session?.adjustmentReset()
        readAdjust()
        if (painted && !adjustPencil) readSliders()
        refresh()
    }

    fun chooseLiquifyKind(kind: LiquifyKind) {
        session?.adjustmentLiquifyKind(kind)
        liquifyPopup = 0
        readAdjust()
    }

    /** Liquify's slider [index] (size, pressure, distortion, momentum) moved to [value]. */
    fun setLiquifyValue(index: Int, value: Float) {
        session?.adjustmentLiquifyValue(index.coerceIn(0, 3).toUInt(), value)
        readAdjust()
    }

    fun changeLiquifyAmount(amount: Float) {
        session?.adjustmentLiquifyAmount(amount)
        readAdjust()
    }

    /** The finger let go of Adjust's slider: that drag is an undo step of its own. */
    fun letGoLiquifyAmount() {
        session?.adjustmentLiquifyAmountEnd()
    }

    fun resetLiquify() {
        session?.adjustmentLiquifyReset()
        liquifyPopup = 0
        readAdjust()
    }

    fun setHsb(h: Float, s: Float, b: Float) {
        session?.adjustmentHsb(h, s, b)
        readAdjust()
    }

    /** The Adjustments button: ends Layer Opacity, Recolor or the open adjustment, else opens its menu. */
    fun adjustmentsPressed() {
        if (switchModes(ModeButton.Adjustments)) toggle(Panel.ADJUSTMENTS)
    }

    // ---- selection ----

    /** The selection button: opens the selection tool, or closes it letting go of the selection. */
    fun toggleSelecting() {
        // open, it closes; else the other modes end
        if (!switchModes(ModeButton.Selection)) return
        panel = Panel.NONE
        pickNext = false
        // each time the tool opens, shapes add to the selection
        selectionRemoves = false
        selecting = true
        refreshView()
        showSelectionLook()
    }

    /**
     * The Selection button held: the selection last made is selected again (the tool opening if it
     * isn't open), and a notice says so.
     */
    fun reloadSelection() {
        val s = session ?: return
        if (!selecting) toggleSelecting()
        if (!s.reloadSelection()) return
        feedback()
        selectionChanged()
        showDone("Selection reloaded")
    }

    fun closeSelecting() {
        selectMarkAt = null
        if (!selecting) return
        // a freehand path still open closes into the selection; with Color Fill, what is selected
        // is filled and the selection ends with it (one undo step, which brings it back)
        val s = session
        freehand = emptyList()
        if (s != null && s.closeSelectionTool(colorFill)) {
            refresh()
            if (layersShown) refreshThumbnails()
        }
        selecting = false
        selectionPopup = SelectionPopup.NONE
        showSelectionLook()
    }

    fun chooseSelectionKind(kind: SelectionKind) {
        // the freehand shapes waiting (an open path closed first) are settled as they joined
        settleSelectionShapes()
        selectionKind = kind
        transformPrefs.edit().putString(SELECTION_KIND, kind.name).apply()
        showSelectionLook()
    }

    /** Add or Remove: what comes next joins so, and the freehand shapes waiting (an open path closed first) are joined so now. */
    fun chooseSelectionRemoves(removes: Boolean) {
        selectionRemoves = removes
        settleSelectionShapes()
    }

    /** The freehand path still open closed, and the shapes waiting joined to the selection as Add or Remove now says: their dashed paths go. */
    private fun settleSelectionShapes() {
        closeFreehand()
        if (session?.settleSelectionShapes(join) == true) selectionChanged()
    }

    /** How a selection joins the one there is: selecting by colour always adds, and so does anything with nothing selected yet (Remove greyed). */
    private val join
        get() = if (selectionRemoves && selectionKind != SelectionKind.AUTOMATIC && hasSelection) SelectionJoin.REMOVE else SelectionJoin.ADD

    /** How the canvas's (shared) touches select while the selection tool is open; none otherwise. */
    fun selectTouch(): io.github.artcraftandroid.procraft.core.SelectTouch? {
        if (!selecting) return null
        val kind = when (selectionKind) {
            SelectionKind.AUTOMATIC -> io.github.artcraftandroid.procraft.core.SelectKind.AUTOMATIC
            SelectionKind.FREEHAND -> io.github.artcraftandroid.procraft.core.SelectKind.FREEHAND
            SelectionKind.RECTANGLE -> io.github.artcraftandroid.procraft.core.SelectKind.RECTANGLE
            SelectionKind.ELLIPSE -> io.github.artcraftandroid.procraft.core.SelectKind.ELLIPSE
        }
        return io.github.artcraftandroid.procraft.core.SelectTouch(kind, join, selectionThreshold)
    }

    /** The freehand path is read at the next frame: a pen sends many moves a frame, each a longer path. */
    private var freehandDue = false

    /** The freehand path as the touches have drawn it (canvas pixels), read once a frame. */
    fun freehandChanged() {
        if (freehandDue) return
        freehandDue = true
        android.view.Choreographer.getInstance().postFrameCallback {
            freehandDue = false
            freehand = session?.freehandPath().orEmpty().chunked(2).mapNotNull { (x, y) -> windowToCanvas(Offset(x, y)) }
        }
    }

    /** The touches made a selection (or a shape dragged out ended). */
    fun selectionTouched() {
        shapeDrag = null
        selectionChanged()
    }

    /** The threshold slid last and not yet shown: shown once a frame, however many moves come in one. */
    private var colourDue: Pair<Offset, Float>? = null

    /** A colour selection's threshold slid from window point [p]: shown as it goes; [done], kept for the next one. */
    fun colourSlid(p: Offset, threshold: Float, done: Boolean) {
        if (!done) {
            val waiting = colourDue != null
            colourDue = p to threshold
            if (!waiting) {
                android.view.Choreographer.getInstance().postFrameCallback {
                    val (at, slid) = colourDue ?: return@postFrameCallback
                    colourDue = null
                    selectByColour(at, slid, live = true)
                }
            }
            return
        }
        // the touches made the selection as it was let go (a move still waiting is left out)
        colourDue = null
        thresholdDrag = null
        selectionThreshold = threshold
        transformPrefs.edit().putFloat(SELECTION_THRESHOLD, threshold).apply()
    }

    /** Closes the freehand path into a selection (a path of fewer than three points is dropped). */
    fun closeFreehand() {
        val s = session ?: return
        // (one drawn within a frame may not have been read yet)
        val drawn = freehand.isNotEmpty() || freehandDue
        freehand = emptyList()
        s.closeFreehand()
        if (drawn) selectionChanged()
    }

    /** Selects by colour at window point [p] with [threshold], shown covered while the threshold is dragged (the engine decides the look meanwhile). */
    private fun selectByColour(p: Offset, threshold: Float, live: Boolean) {
        val s = session ?: return
        thresholdDrag = if (live) p to threshold else null
        s.selectByColour(p.x, p.y, threshold, join, live)
        selectionChanged()
    }

    // ColorDrop: the colour dragged from the colour button (or a swatch) and dropped on the canvas
    // fills the area around where it lands

    /** What the ColorDrop band under the top bar shows. */
    enum class DropBand { NONE, DRAGGING, DROPPED, FILLING }

    var dropBand by mutableStateOf(DropBand.NONE)
        private set

    /** The dragged colour's dot (window pixels) and its colour (0xRRGGBB), while it is dragged. */
    var dropDot by mutableStateOf<Pair<Offset, Int>?>(null)
        private set

    /** The dragged colour as it is drawn (the core's spring), while it is dragged. */
    var dropBlob by mutableStateOf<io.github.artcraftandroid.procraft.core.ColourBlob?>(null)
        private set

    /** The colour button's centre and the side bar, where they are (window pixels): over the bars a dragged colour shrinks the further it is from the button. */
    var dropButton: Offset? = null
    var sideBarBounds: androidx.compose.ui.geometry.Rect? = null

    /** Whether window point [p] is over the top bar or the side bar while they show. */
    fun overBars(p: Offset): Boolean =
        io.github.artcraftandroid.procraft.ui.overBars(p, io.github.artcraftandroid.procraft.ui.Pc.barShown.value * density, sideBarBounds, barsHidden)

    /** Where the panels open over the canvas are (window pixels), by what put each there. */
    private val covering = HashMap<Any, androidx.compose.ui.geometry.Rect>()

    /** [key]'s panel covers [bounds] of the canvas (window pixels), or (none) no longer shows. */
    fun covers(key: Any, bounds: androidx.compose.ui.geometry.Rect?) {
        if (bounds == null) covering.remove(key) else covering[key] = bounds
    }

    /** Whether window point [p] is over the bars or a panel open over the canvas. */
    fun overInterface(p: Offset): Boolean = io.github.artcraftandroid.procraft.ui.overInterface(
        p, io.github.artcraftandroid.procraft.ui.Pc.barShown.value * density, sideBarBounds, barsHidden, covering.values,
    )

    /** The threshold the colour fills with (0..1), kept from one drop to the next. */
    var dropThreshold by mutableFloatStateOf(transformPrefs.getFloat(DROP_THRESHOLD, 0.5f))
        private set

    /** Whether the threshold is being slid: its row shows under the band. */
    var dropSliding by mutableStateOf(false)
        private set

    /** Where a dragged colour let go fills nothing (the colour panel, while open), window pixels. */
    var dropAvoid: androidx.compose.ui.geometry.Rect? = null

    /** The swatch's colour when a swatch was dropped (filling goes on with it); else the current colour. */
    private var dropSwatch: Int? = null
    private var dropBandTimer: kotlinx.coroutines.Job? = null

    /** The colour being dragged: where it is and whether it has come to rest (the core's rules). */
    private var colourDrag: io.github.artcraftandroid.procraft.core.ColourDrag? = null

    /** The dragged colour's fills, made on the fill's thread: the main thread never waits for one. */
    private val drops: ColorDropFlow by lazy {
        ColorDropFlow(
            object : DropPours {
                override fun drop(at: Offset, colour: Int, threshold: Float): DropPours.Dropped {
                    val s = session ?: return DropPours.Dropped.NOTHING
                    // (the current layer asked here too: a fill still being made held it)
                    if (s.whyUnpainted() != null) return DropPours.Dropped.BLOCKED
                    val (r, g, b) = Triple(((colour shr 16) and 0xFF) / 255f, ((colour shr 8) and 0xFF) / 255f, (colour and 0xFF) / 255f)
                    // made at once, and shown spreading in from where it landed
                    return if (s.pourDrop(at.x, at.y, r, g, b, threshold)) DropPours.Dropped.POURED else DropPours.Dropped.NOTHING
                }

                override fun pour(at: Offset, r: Float, g: Float, b: Float, threshold: Float): Boolean =
                    session?.pourBegin(at.x, at.y, r, g, b, threshold) == true

                override fun threshold(threshold: Float) {
                    session?.pourThreshold(threshold)
                }

                override fun end(keep: Boolean) {
                    session?.pourEnd(keep, null)
                }
            },
            run = { block -> pourThread.execute(block) },
            post = { block -> mainHandler.post(block) },
        ).also { it.onBusy = { busy -> dropFilling = busy } }
    }

    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())

    /** A dropped colour's fill is being made or kept: the screen takes no touch until it is (it goes on drawing). */
    var dropFilling by mutableStateOf(false)
        private set

    /**
     * A colour starts being dragged from the colour button, or [swatch] from the palette, at
     * uptime [ms], by a pen or not ([pen]), pulled out [from] the button's centre or the swatch.
     */
    fun dropDragStart(at: Offset, swatch: Int? = null, pen: Boolean = false, ms: Long = android.os.SystemClock.uptimeMillis(), from: Offset = at) {
        if (swatch == null) {
            closePanels()
            // pulled down from the top edge: the system's bars it may show go again
            hideSystemBars?.invoke()
        }
        dropBandTimer?.cancel()
        dropSwatch = swatch
        dropDot = at to (swatch ?: colorRgb())
        dropBand = DropBand.DRAGGING
        drops.start()
        colourDrag = io.github.artcraftandroid.procraft.core.ColourDrag(at.x / density, at.y / density, ms.toDouble(), pen, dropThreshold)
        // with the system's animations off it neither stretches nor wobbles
        val still = !android.animation.ValueAnimator.areAnimatorsEnabled()
        dropBlob = io.github.artcraftandroid.procraft.core.ColourBlob(from.x / density, from.y / density, swatch == null, pen, still, ms.toDouble())
        blobTo(at)
    }

    /** The drawn colour goes after window point [p]. */
    private fun blobTo(p: Offset) {
        val button = dropButton ?: p
        val overBar = p.y <= io.github.artcraftandroid.procraft.ui.Pc.barShown.value * density || sideBarBounds?.contains(p) == true
        dropBlob?.pointTo(p.x / density, p.y / density, overBar, button.x / density, button.y / density)
    }

    /** The dragged colour's pointer moved to [at] at uptime [ms]: the dot follows, or, resting, the threshold slides. */
    fun dropDragMove(at: Offset, ms: Long = android.os.SystemClock.uptimeMillis()) {
        val drag = colourDrag ?: return
        val step = drag.moved(at.x / density, at.y / density, ms.toDouble())
        val dot = Offset(step.dotX * density, step.dotY * density)
        dropDot = dropDot?.let { dot to it.second }
        blobTo(dot)
        if (!step.slid) return
        when (drops.fill) {
            ColorDropFlow.Fill.PENDING, ColorDropFlow.Fill.POURED -> {
                dropThreshold = step.threshold.coerceIn(0f, 1f)
                dropSliding = true
                drops.slide(dropThreshold)
            }
            ColorDropFlow.Fill.NONE -> {
                dropThreshold = step.threshold
                dropSliding = true
                pourBegin(dot)
            }
            ColorDropFlow.Fill.REFUSED -> Unit
        }
    }

    /**
     * When (uptime ms) the dragged colour comes to rest if its pointer stays; null once it has, or
     * while it waits for a move after a rest off the artwork.
     */
    fun dropRestDue(): Long? = colourDrag?.restDue()?.toLong()

    /**
     * The time is uptime [ms]: the dragged colour comes to rest if it is due, on the artwork off
     * the bars, and fills there at once, the fill showing instead of the dot (a slide then sets
     * the threshold).
     */
    fun dropDragRest(ms: Long) {
        val drag = colourDrag ?: return
        val step = drag.now()
        val dot = Offset(step.dotX * density, step.dotY * density)
        val rests = drag.rest(
            ms.toDouble(),
            dot.y > io.github.artcraftandroid.procraft.ui.Pc.barShown.value * density &&
                dropAvoid?.contains(dot) != true &&
                session?.pourLands(dot.x, dot.y) == true,
        )
        if (!rests || drops.fill != ColorDropFlow.Fill.NONE) return
        pourBegin(dot)
    }

    /** The dragged colour let go at [at] (null: somewhere it doesn't fill, like the top bar). */
    fun dropDragEnd(at: Offset?) {
        if (dropSwatch == null) hideSystemBars?.invoke()
        val step = colourDrag?.now()
        colourDrag = null
        dropBlob = null
        // come to rest, it fills where it rests (already, if its threshold was slid)
        val rested = step?.takeIf { it.resting }?.let { Offset(it.dotX * density, it.dotY * density) }
        val made = drops.fill
        dropDot = null
        // filled already: kept; else it fills where it is let go and that is kept (being filled, the
        // fill's thread knows which)
        val there = if (at != null) rested ?: at else null
        val tried = there?.takeIf { made != ColorDropFlow.Fill.POURED && dropAvoid?.contains(it) != true && dropAllowed() }
        // the band offers to go on filling for a moment
        if (made == ColorDropFlow.Fill.POURED) droppedBand()
        drops.release(tried, dropSwatch ?: colorRgb(), dropThreshold, blocked = { currentTakesChanges(paint = true) }) { kept ->
            if (kept) {
                if (dropSliding) transformPrefs.edit().putFloat(DROP_THRESHOLD, dropThreshold).apply()
                dropSliding = false
                if (made != ColorDropFlow.Fill.POURED) droppedBand()
                drops.afterFills { refresh() }
            } else if (dropBand == DropBand.DRAGGING) {
                dropBand = DropBand.NONE
            }
        }
    }

    /** The band says the colour was dropped, and offers to go on filling, for a moment. */
    private fun droppedBand() {
        dropBand = DropBand.DROPPED
        dropBandTimer?.cancel()
        dropBandTimer = viewModelScope.launch {
            kotlinx.coroutines.delay(DROP_BAND_MS)
            if (dropBand == DropBand.DROPPED) dropBand = DropBand.NONE
        }
    }

    /** Continue filling: each touch on the canvas fills, until [endFilling]. */
    fun continueFilling() {
        dropBandTimer?.cancel()
        dropBand = DropBand.FILLING
    }

    /** ColorDrop's filling ends, and Recolor with it. */
    fun endFilling() {
        endDropBand()
        endRecolor()
    }

    /** ColorDrop's band goes, and Continue filling with it. */
    private fun endDropBand() {
        dropBandTimer?.cancel()
        if (dropBand != DropBand.NONE) dropBand = DropBand.NONE
        dropSliding = false
    }

    /**
     * Fills from window point [p] with the dropped colour, on the fill's thread: the dot goes once it
     * has filled; nothing is tried again until the colour is let go if it can't.
     */
    private fun pourBegin(p: Offset) {
        if (session == null) return
        if (!dropAllowed()) {
            drops.refuse()
            return
        }
        drops.begin(p, dropSwatch ?: colorRgb(), dropThreshold, poured = { dropDot = null }, blocked = { currentTakesChanges(paint = true) })
    }

    /**
     * Whether a dropped colour may fill: the current layer takes it (else a dialog says why; asked
     * here while no fill is being made, else on the fill's thread, which a fill holds) and isn't
     * text (which takes no colour until it is rasterized).
     */
    private fun dropAllowed(): Boolean {
        if (drops.pending == 0 && !currentTakesChanges(paint = true)) return false
        if (currentIsText()) {
            askRasterize = true
            return false
        }
        return true
    }

    /** Continue filling: the colour and threshold the canvas's (shared) touches fill with; none when not filling. */
    fun touchFill(): io.github.artcraftandroid.procraft.core.Fill? {
        if (dropBand != DropBand.FILLING) return null
        val c = dropSwatch ?: colorRgb()
        return io.github.artcraftandroid.procraft.core.Fill(((c shr 16) and 0xFF) / 255f, ((c shr 8) and 0xFF) / 255f, (c and 0xFF) / 255f, dropThreshold)
    }

    /**
     * Continue filling's touch fills from window point [at] with [fill], on the fill's thread: the main
     * thread goes on meanwhile (a whole layer's fill takes a while on a large canvas).
     */
    fun tapFill(at: Offset, fill: io.github.artcraftandroid.procraft.core.Fill) = drops.tap(at, fill.r, fill.g, fill.b, fill.threshold)

    /** Continue filling's touch's fill ends, on the fill's thread once it is made: [keep] makes it an undo step. */
    fun tapFillEnd(keep: Boolean) = drops.tapEnd(keep)

    /**
     * Whether Continue filling's touch may fill: the current layer takes it (else a dialog says why).
     * Asked while no fill is being made; with one under way (which holds the canvas) the touch goes
     * on as the last did, and the fill's thread finds out.
     */
    fun tapFillAllowed(): Boolean = drops.pending > 0 || currentTakesChanges(paint = true)

    /** The touches' fill was let go of (kept, or taken back by a second finger): a slid threshold is kept for the next. */
    fun filled() {
        if (dropSliding) transformPrefs.edit().putFloat(DROP_THRESHOLD, dropThreshold).apply()
        dropSliding = false
        // what the fill changed read once it is made (the main thread doesn't wait for it)
        drops.afterFills { refresh() }
    }

    /** The fill under way redone with [threshold], which is kept for the next. */
    fun pourThreshold(threshold: Float) {
        val s = session ?: return
        val t = threshold.coerceIn(0f, 1f)
        dropThreshold = t
        dropSliding = true
        pourLater("threshold") { s.pourThreshold(t) }
    }

    /** A fill a plugin is finishing, on a thread of its own: nothing is touched until it is done. */
    var fillFinishing by mutableStateOf(false)
        private set

    /** Waits, the screen free, for a fill a plugin is finishing, saying so if it takes a while. */
    private fun watchFill(s: CanvasSession) {
        if (fillFinishing || !s.pourFinishing()) return
        fillFinishing = true
        viewModelScope.launch {
            val since = android.os.SystemClock.uptimeMillis()
            var said = false
            while (s.pourFinishing()) {
                kotlinx.coroutines.delay(16)
                if (!said && android.os.SystemClock.uptimeMillis() - since >= FILL_SAYS_MS) {
                    said = true
                    showNotice("Finishing the fill…")
                }
            }
            fillFinishing = false
            refresh()
        }
    }

    /** A fill's work (and feathering's), in order, off the main thread (a slid threshold redoes the whole fill). */
    private val pourThread = java.util.concurrent.Executors.newSingleThreadExecutor()

    /** The latest of each kind of change waiting for the fill's thread (a threshold, a point, a colour). */
    private val pourLatest = java.util.concurrent.ConcurrentHashMap<String, () -> Unit>()

    /** Runs [block] on the fill's thread, unless another of its [kind] is given before it gets there. */
    private fun pourLater(kind: String, block: () -> Unit) {
        if (pourLatest.put(kind, block) == null) pourThread.execute { pourLatest.remove(kind)?.invoke() }
    }

    /** Runs [block] on the fill's thread once what is queued there is done, and waits for it. */
    private fun <T> pourNow(block: () -> T): T = pourThread.submit(java.util.concurrent.Callable(block)).get()

    // Recolor: the area under a reticle takes the current colour. Dragged about, the fill follows it;
    // a tap keeps the fill and starts again where it lands

    /** Recolor is on. */
    var recoloring by mutableStateOf(false)
        private set

    /** Where the reticle is, canvas pixels. */
    var recolorPoint by mutableStateOf<Offset?>(null)
        private set

    /** Recolor's threshold (its Flood slider, 0..1), kept from one time to the next. */
    var recolorThreshold by mutableFloatStateOf(transformPrefs.getFloat(RECOLOR_THRESHOLD, 0f))
        private set

    /** The reticle where the core has it (canvas pixels). */
    private fun readRecolorPoint() {
        recolorPoint = session?.recolorPoint()?.let { windowToCanvas(Offset(it[0], it[1])) }
    }

    /** Recolor on, the reticle in the middle of the screen, or off (keeping what it filled). */
    fun toggleRecolor() {
        if (recoloring) {
            switchModes(ModeButton.Recolor)
            return
        }
        val s = session ?: return
        if (!currentTakesChanges()) return
        // text takes no colour until it is rasterized
        if (currentIsText()) {
            askRasterize = true
            return
        }
        switchModes(ModeButton.Recolor)
        closePanels()
        recoloring = true
        val c = colorRgb()
        val (r, g, b) = Triple(((c shr 16) and 0xFF) / 255f, ((c shr 8) and 0xFF) / 255f, (c and 0xFF) / 255f)
        val t = recolorThreshold
        // the shared core keeps it (crates/core recolor.rs); its fills run on the fill thread
        pourNow { s.recolorStart(screenCentre.x, screenCentre.y, r, g, b, t) }
        readRecolorPoint()
        refresh()
    }

    /** The touches dragged the reticle to window point [at]: shown there at once, the fill following on the fill thread. */
    fun recolorMoveTo(at: Offset) {
        val s = session ?: return
        recolorPoint = windowToCanvas(at) ?: return
        pourLater("point") { s.recolorMoveTo(at.x, at.y) }
    }

    /** A tap while recoloring: the fill so far is kept, and the reticle starts again at [p]. */
    fun recolorTap(p: Offset) {
        val s = session ?: return
        pourNow { s.recolorTap(p.x, p.y) }
        readRecolorPoint()
        refresh()
    }

    /** The Flood slider moved to [t]: the fill redone with it. */
    fun recolorThresholdTo(t: Float) {
        val s = session ?: return
        val v = t.coerceIn(0f, 1f)
        recolorThreshold = v
        if (recoloring) pourLater("threshold") { s.recolorThreshold(v) }
    }

    /** Recolor ends, keeping what it filled. */
    fun endRecolor() {
        if (!recoloring) return
        val s = session
        if (s != null) pourNow { s.recolorEnd() }
        recoloring = false
        recolorPoint = null
        transformPrefs.edit().putFloat(RECOLOR_THRESHOLD, recolorThreshold).apply()
        refresh()
    }

    fun invertSelection() {
        session?.selectInvert()
        selectionChanged()
    }

    fun copySelectionToLayer() {
        val s = session ?: return
        s.copySelectionToLayer() ?: return
        s.selectNone()
        selectionChanged()
        refresh()
        if (layersShown) refreshThumbnails()
    }

    /** The feather popover's amount (0..1): the selection's edges softened from how they were before. */
    fun featherTo(amount: Float) {
        featherAmount = amount
        // a big selection takes a while: off the main thread, the newest amount when it gets there
        val s = session ?: return
        pourLater("feather") { s.selectFeather(amount) }
    }

    /** The feather's slider let go of: the line where the selection fades out goes (after the feathering on its way). */
    fun featherLetGo() {
        val s = session ?: return
        pourThread.execute { s.selectFeatherLetGo() }
    }

    fun openSelectionPopup(p: SelectionPopup) {
        selectionPopup = if (selectionPopup == p) SelectionPopup.NONE else p
        if (selectionPopup == SelectionPopup.FEATHER) featherAmount = 0f
        session?.let { savedSelections = it.savedSelectionCount().toInt() }
        if (selectionPopup == SelectionPopup.SAVED) loadSavedThumbnails()
    }

    fun saveSelection() {
        savedSelections = session?.saveSelection()?.toInt() ?: savedSelections
        loadSavedThumbnails()
    }

    private fun loadSavedThumbnails() {
        val s = session ?: return
        savedThumbnails.clear()
        for (i in 0 until savedSelections) {
            val t = s.savedSelectionThumbnail(i.toUInt(), 128u, 92u) ?: continue
            val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
            savedThumbnails[i] = bitmap.asImageBitmap()
        }
    }

    fun loadSelection(i: Int) {
        session?.loadSelection(i.toUInt())
        selectionChanged()
    }

    fun deleteSavedSelection(i: Int) {
        val s = session ?: return
        s.deleteSavedSelection(i.toUInt())
        savedSelections = s.savedSelectionCount().toInt()
        loadSavedThumbnails()
    }

    /** Undo or redo may have brought a deleted kept selection back, or deleted it again: the list reads again. */
    private fun followSavedSelections() {
        val now = session?.savedSelectionCount()?.toInt() ?: return
        if (now == savedSelections) return
        savedSelections = now
        loadSavedThumbnails()
    }

    /** Color Fill on or off: what is selected shows covered by the colour, filled as the tool closes. */
    fun toggleColorFill() {
        colorFill = !colorFill
        transformPrefs.edit().putBoolean(COLOR_FILL, colorFill).apply()
        showSelectionLook()
    }

    fun clearSelection() {
        closeFreehand()
        session?.selectNone()
        selectionChanged()
    }

    private fun selectionChanged() {
        val s = session ?: return
        hasSelection = s.hasSelection()
        showSelectionLook()
    }

    /**
     * Bands over what is not selected, except while selecting by colour, which tints what is, and
     * with Color Fill on in the selection tool, which covers it with the colour.
     */
    private fun showSelectionLook() {
        val look = when {
            selecting && colorFill -> SelectionDisplay.COLOUR_FILL
            selecting && selectionKind == SelectionKind.AUTOMATIC -> SelectionDisplay.TINT
            else -> SelectionDisplay.STRIPES
        }
        session?.setSelectionDisplay(look)
        refreshTakenBox()
    }

    /** The box round the strokes the selection takes, and the shapes' paths, read again while the selection tool is open. */
    private fun refreshTakenBox() {
        takenBox = if (selecting && hasSelection) session?.takenPluginItemsBox().orEmpty() else emptyList()
        selectionOutlines = if (selecting && hasSelection) {
            session?.selectionOutlines().orEmpty().map { path -> List(path.size / 2) { Offset(path[2 * it], path[2 * it + 1]) } }
        } else {
            emptyList()
        }
    }

    /** Window pixels to canvas pixels through the view, or none when it cannot be inverted. */
    fun windowToCanvas(p: Offset): Offset? {
        val (a, b, c, d) = viewMatrix
        val e = viewMatrix[4]
        val f = viewMatrix[5]
        val det = a * d - b * c
        if (kotlin.math.abs(det) < 1e-9f) return null
        val x = p.x - e
        val y = p.y - f
        return Offset((d * x - c * y) / det, (a * y - b * x) / det)
    }

    fun canvasToWindow(p: Offset): Offset {
        val m = viewMatrix
        return Offset(m[0] * p.x + m[2] * p.y + m[4], m[1] * p.x + m[3] * p.y + m[5])
    }

    // ---- transform ----

    /** The transform button: opens transform on the current layer, or keeps it and closes. */
    fun toggleTransform() {
        // a picture being placed on a model is kept
        if (modelPictureBox != null) {
            endModelPicture(keep = true)
            return
        }
        if (transforming) {
            switchModes(ModeButton.Transform)
            return
        }
        val s = session ?: return
        if (!currentTakesChanges()) return
        switchModes(ModeButton.Transform)
        panel = Panel.NONE
        pickNext = false
        s.transformSetInterpolation(interpolation)
        s.transformSetGuides(guides)
        transformBox = s.transformBegin()
        // nothing there to move: it says so and stays out of transform
        if (transformBox == null) {
            showNotice(s.transformRefusal())
            return
        }
        // a warp lays its mesh over what began
        transformBox = s.transformSetKind(transformKind) ?: transformBox
        transformPopup = TransformPopup.NONE
        refreshView()
        transforming = true
    }

    /** Ends transform: [commit] keeps the change as one undo step, otherwise the layer goes back. */
    fun endTransform(commit: Boolean) {
        if (!transforming) return
        session?.transformEnd(commit)
        transforming = false
        transformBox = null
        transformPopup = TransformPopup.NONE
        transformNumeric = null
        refresh()
        if (layersShown) refreshThumbnails()
    }

    fun chooseTransformKind(kind: TransformKind) {
        transformKind = kind
        session?.transformSetKind(kind)?.let { transformBox = it }
        transformPrefs.edit().putString(TRANSFORM_KIND, kind.name).apply()
    }

    fun chooseInterpolation(i: Interpolation) {
        interpolation = i
        session?.transformSetInterpolation(i)
        transformPrefs.edit().putString(INTERPOLATION, i.name).apply()
    }

    fun toggleAdvancedMesh() {
        advancedMesh = !advancedMesh
        transformPrefs.edit().putBoolean(ADVANCED_MESH, advancedMesh).apply()
        showDone("Advanced mesh " + if (advancedMesh) "on" else "off")
    }

    fun changeGuides(g: GuideSettings) {
        if (g.snapping != guides.snapping) showDone("Snapping " + if (g.snapping) "on" else "off")
        else if (g.magnetics != guides.magnetics) showDone("Magnetics " + if (g.magnetics) "on" else "off")
        guides = g
        session?.transformSetGuides(g)
        transformPrefs.edit()
            .putBoolean(MAGNETICS, g.magnetics)
            .putBoolean(SNAPPING, g.snapping)
            .putFloat(SNAP_DISTANCE, g.distance)
            .putFloat(SNAP_VELOCITY, g.velocity)
            .apply()
    }

    private inline fun <reified E : Enum<E>> enumPref(key: String, default: E): E =
        transformPrefs.getString(key, null)?.let { name -> enumValues<E>().firstOrNull { it.name == name } } ?: default

    fun transformAction(action: TransformAction) {
        transformPopup = TransformPopup.NONE
        transformBox = session?.transformApply(action) ?: transformBox
    }

    /** The box after a drag step on the canvas. */
    fun transformMoved(box: TransformBox?) {
        if (box != null) transformBox = box
    }

    /**
     * Numeric entry open beside the node at window point [at]: for the box's angle (the rotation
     * handle) or its size; to the node's right when it is on the box's right side ([right]), else to its left.
     */
    data class TransformNumeric(val angle: Boolean, val at: Offset, val right: Boolean = false)

    var transformNumeric by mutableStateOf<TransformNumeric?>(null)

    fun transformSetSize(width: Float, height: Float) = transformMoved(session?.transformSetSize(width, height))

    fun transformSetAngle(degrees: Float) = transformMoved(session?.transformSetAngle(degrees))

    /** Re-reads the view, after a gesture moved it, while something is drawn over the canvas. */
    /** Fits the canvas to the screen, settling into place; what is drawn over it follows each frame. */
    fun settleToFit() {
        session?.settleToFit()
        followView()
    }

    /** What is drawn over the canvas follows the view each frame while it moves into place. */
    fun followView() {
        val s = session ?: return
        settling?.cancel()
        settling = viewModelScope.launch {
            val until = System.nanoTime() + (s.viewSettleSeconds() * 1e9).toLong() + SETTLE_MARGIN_NS
            while (System.nanoTime() < until && s.viewMoving()) {
                refreshView()
                kotlinx.coroutines.delay(FRAME_MS)
            }
            refreshView()
        }
    }

    private var settling: kotlinx.coroutines.Job? = null

    fun refreshView() {
        session?.let {
            viewMatrix = it.viewMatrix()
            // the guide's lines follow the canvas
            guide = it.guide()
        }
        // and the crop's frame, what it darkens and what it shows past the canvas
        if (cropRect != null) readCrop()
        // the shape's handles follow the canvas
        if (quickShape != null) quickShape = session?.quickshapeInfo()
    }

    /** The interface hidden or shown again (not while transforming). */
    fun toggleBars() {
        if (!switchModes(ModeButton.Bars)) return
        barsHidden = !barsHidden
        autoHidBars = false
        if (barsHidden) panel = Panel.NONE
    }

    /** Automatic Full Screen hid the bars (they come back after its delay; hidden by hand they stay). */
    private var autoHidBars = false

    /** When a stroke was last laid ([System.nanoTime]). */
    private var lastLaid = 0L

    /** The look, the delay after the last stroke, whether the bars come back. */
    private var autoBarsBack: kotlinx.coroutines.Job? = null

    /**
     * Automatic Full Screen, after each touch: while a stroke is laid the bars step aside if they
     * cover any of the canvas; once none has been laid for the delay set they come back (the shared
     * core decides: [io.github.artcraftandroid.procraft.core.autoBarsStep]).
     */
    fun followAutoBars() {
        val s = session ?: return
        if (!barsHidden) autoHidBars = false
        val on = gestures.isOn(GesturePurpose.FULL_SCREEN, "AUTO")
        if (!on && !autoHidBars) return
        val painting = s.layingStroke()
        val now = System.nanoTime()
        if (painting) lastLaid = now
        val delay = gestures.delay(GesturePurpose.FULL_SCREEN).toDouble()
        val step = io.github.artcraftandroid.procraft.core.autoBarsStep(
            on, painting, !barsHidden, autoHidBars, painting && !barsHidden && barsCoverCanvas(), (now - lastLaid) / 1e9, delay,
        )
        when (step) {
            io.github.artcraftandroid.procraft.core.BarsStep.HIDE -> {
                barsHidden = true
                autoHidBars = true
            }
            io.github.artcraftandroid.procraft.core.BarsStep.SHOW -> {
                barsHidden = false
                autoHidBars = false
            }
            io.github.artcraftandroid.procraft.core.BarsStep.STAY -> {}
        }
        // let go: looked at again once the delay has gone
        autoBarsBack?.cancel()
        if (autoHidBars && !painting) {
            autoBarsBack = viewModelScope.launch {
                kotlinx.coroutines.delay((delay * 1000).toLong().coerceAtLeast(0L) + 1L)
                followAutoBars()
            }
        }
    }

    /** Whether the top bar or the side bar covers any of the canvas on the window. */
    private fun barsCoverCanvas(): Boolean {
        val (w, h) = canvasSize()
        if (w <= 0 || h <= 0) return false
        val corners = listOf(Offset(0f, 0f), Offset(w.toFloat(), 0f), Offset(0f, h.toFloat()), Offset(w.toFloat(), h.toFloat())).map(::canvasToWindow)
        val box = listOf(corners.minOf { it.x }, corners.minOf { it.y }, corners.maxOf { it.x }, corners.maxOf { it.y })
        val side = sideBarBounds?.let { listOf(it.left, it.top, it.right, it.bottom) }.orEmpty()
        return io.github.artcraftandroid.procraft.core.barsCoverCanvas(box, io.github.artcraftandroid.procraft.ui.Pc.barShown.value * density, side)
    }

    /** A stroke finished: its layer's thumbnail and the undo state changed. */
    fun strokeEnded() {
        // a snapped shape the pen moved: its handles where it now is
        if (quickShape != null) quickShape = session?.quickshapeInfo() ?: quickShape
        // a stroke on a locked or hidden layer, or a group, drew nothing: say why (text layers ask to rasterize instead)
        if (adjustment == null && !currentIsText()) currentTakesChanges(paint = true)
        refreshFlags()
        if (animation != null) refreshFrameThumbnails()
        refreshReference()
        recordFrame()
        // the stroke's colour went into the history (painting with the brush, not an adjustment on)
        history = colourHistory.colours().map { it.toInt() }
        if (layersShown) layers.firstOrNull { it.current }?.let { loadThumbnail(it.id) }
    }

    // ---- Animation Assist ----

    /** Animation Assist's settings while it is on. */
    var animation by mutableStateOf<io.github.artcraftandroid.procraft.core.AnimationSettings?>(null)
        private set

    /** The frames' layers, bottom first, and which one is current. */
    var animationFrames by mutableStateOf<List<ULong>>(emptyList())
        private set

    /** The timeline's places that play: all but a background frame's and a foreground frame's. */
    var playedSlots by mutableStateOf<List<Int>>(emptyList())
        private set
    var currentFrame by mutableStateOf<Int?>(null)
        private set

    /** The timeline's places: each frame's index, again for each frame it is held. */
    var frameSlots by mutableStateOf<List<Int>>(emptyList())
        private set

    /** The frame and how far into its hold the timeline was last left. */
    private var heldAt by mutableStateOf(0 to 0)

    /** How far into its hold the current frame is shown (0: the frame itself). */
    val heldPlace: Int
        get() {
            val f = currentFrame ?: return 0
            return if (heldAt.first == f) heldAt.second.coerceAtMost(frameSlots.count { it == f } - 1).coerceAtLeast(0) else 0
        }

    /** The timeline's place in the middle. */
    val currentSlot: Int?
        get() = currentFrame?.let { f -> frameSlots.indexOf(f).takeIf { it >= 0 }?.plus(heldPlace) }

    /** Playing: the timeline's place shown. */
    var playingSlot by mutableStateOf<Int?>(null)
        private set

    /** Each frame's picture for the timeline. */
    val frameThumbnails = mutableStateMapOf<ULong, ImageBitmap>()

    /** Playing: the frame shown. */
    var playingFrame by mutableStateOf<Int?>(null)
        private set
    private var playJob: Job? = null

    var animationSettingsOpen by mutableStateOf(false)
    var frameOptionsOpen by mutableStateOf(false)

    fun changeAnimationAssist(on: Boolean) {
        stopPlaying()
        session?.setAnimationAssist(on)
        refresh()
    }

    fun changePageAssist(on: Boolean) {
        stopPlaying()
        session?.setPageAssist(on)
        refresh()
    }

    /** Re-reads Animation Assist from the session (after any change to the layers). */
    private fun refreshAnimation() {
        val s = session ?: return
        val settings = s.animationSettings()
        animation = settings
        if (settings == null) {
            animationFrames = emptyList()
            frameSlots = emptyList()
            playedSlots = emptyList()
            currentFrame = null
            animationSettingsOpen = false
            frameOptionsOpen = false
            return
        }
        animationFrames = s.animationFrames()
        frameSlots = s.animationSequence().map { it.toInt() }
        playedSlots = s.animationPlayedPlaces().map { it.toInt() }
        currentFrame = s.currentFrame()?.toInt()
        refreshFrameThumbnails()
    }

    private var frameThumbJob: Job? = null

    /**
     * Reads every frame's picture for the timeline again. One the core has none of yet (the artwork
     * just opened, its canvas not made yet, or a stroke still being laid) keeps the picture it shows
     * and is asked for again shortly, until it comes: asked for once as the artwork opened, the
     * timeline stayed blank until the layers next changed (#445).
     */
    private fun refreshFrameThumbnails() {
        val s = session ?: return
        val ids = animationFrames
        frameThumbJob?.cancel()
        frameThumbJob = viewModelScope.launch {
            var asking = ids
            var wait = FRAME_THUMB_AGAIN_MS
            val until = android.os.SystemClock.uptimeMillis() + FRAME_THUMB_GIVE_UP_MS
            while (asking.isNotEmpty() && session === s) {
                val later = mutableListOf<ULong>()
                for (id in asking) {
                    val picture = withContext(Dispatchers.Default) {
                        when (val p = runCatching { s.framePicture(id, FRAME_THUMB_SIDE.toUInt()) }.getOrNull()) {
                            is io.github.artcraftandroid.procraft.core.FramePicture.Shown -> {
                                val t = p.picture
                                val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
                                bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
                                bitmap.asImageBitmap()
                            }
                            else -> p
                        }
                    }
                    when (picture) {
                        is androidx.compose.ui.graphics.ImageBitmap -> frameThumbnails[id] = picture
                        io.github.artcraftandroid.procraft.core.FramePicture.Blank -> frameThumbnails.remove(id)
                        // none yet: the one shown stays until it comes
                        else -> later += id
                    }
                }
                if (later.isEmpty() || android.os.SystemClock.uptimeMillis() > until) break
                kotlinx.coroutines.delay(wait)
                wait = (wait * 2).coerceAtMost(FRAME_THUMB_AGAIN_MOST_MS)
                asking = later
            }
        }
    }

    fun changeAnimation(f: (io.github.artcraftandroid.procraft.core.AnimationSettings) -> io.github.artcraftandroid.procraft.core.AnimationSettings) {
        val s = session ?: return
        val a = animation ?: return
        s.setAnimationSettings(f(a))
        animation = s.animationSettings()
    }

    /** Place [slot] comes to the middle, its frame the one drawn on (a tap on the current one opens its options). */
    fun tapFrame(slot: Int) {
        if (playingFrame != null) stopPlaying()
        if (slot == currentSlot) {
            frameOptionsOpen = !frameOptionsOpen
            animationSettingsOpen = false
            return
        }
        frameOptionsOpen = false
        goToSlot(slot)
    }

    private fun goToSlot(slot: Int) {
        val frame = frameSlots.getOrNull(slot) ?: return
        heldAt = frame to slot - frameSlots.indexOf(frame)
        if (frame != currentFrame) animationFrames.getOrNull(frame)?.let { selectLayer(it) }
    }

    /** The timeline dragged: playing stops and the frame's options close. */
    fun beginScrub() {
        stopPlaying()
        frameOptionsOpen = false
    }

    /** The timeline dragged past frame [i]: it shows alone, as playing shows frames. */
    fun scrubFrame(i: Int) {
        if (i in animationFrames.indices) session?.setPlayFrame(i.toUInt())
    }

    /**
     * The timeline let go with place [slot] in its middle: its frame becomes the current one, as
     * a tap makes it (null: nothing chosen, the current frame shows again).
     */
    fun endScrub(slot: Int?) {
        if (slot != null) goToSlot(slot)
        session?.setPlayFrame(null)
    }

    fun addFrame() {
        stopPlaying()
        frameOptionsOpen = false
        layerChange { if (it.addFrame() == 0uL) message = noRoom() }
    }

    private fun currentFrameLayer(): LayerInfo? = currentFrame?.let { animationFrames.getOrNull(it) }?.let { id -> layers.firstOrNull { it.id == id } }

    /** The frame copied; on a held place it splits there, the copy taking over. */
    fun duplicateFrame() {
        frameOptionsOpen = false
        val held = heldPlace
        val layer = currentFrameLayer() ?: return
        if (held > 0) layerChange { if (it.splitHeldFrame(layer.id, held.toUInt()) == null) message = noRoom() } else duplicate(layer)
    }

    /** A plugin's In-between: a frame drawn between this frame and the next by the plugin (off the main thread: it takes a moment), made current. */
    fun addInbetween() {
        frameOptionsOpen = false
        val layer = currentFrameLayer() ?: return
        val s = session ?: return
        viewModelScope.launch {
            val made = withContext(Dispatchers.Default) { s.addInbetween(layer.id) }
            if (made == null) message = "An in-between goes between two frames of one layer each, with something drawn." else layerChange { }
        }
    }

    /** A plugin's action [key] from the frame options, run with that frame's layer current. */
    fun runFrameAction(key: String) {
        frameOptionsOpen = false
        val layer = currentFrameLayer() ?: return
        session?.selectLayer(layer.id)
        runPluginAction(key)
    }

    /** The frame deleted; on a held place it is held one frame less. */
    fun deleteFrame() {
        frameOptionsOpen = false
        val layer = currentFrameLayer() ?: return
        if (heldPlace > 0) layerChange { it.dropHeldFrame(layer.id) } else delete(layer)
    }

    fun frameHold(): Int = currentFrame?.let { animationFrames.getOrNull(it) }?.let { session?.frameHold(it)?.toInt() } ?: 0

    var holdVersion by mutableStateOf(0)
        private set

    fun changeFrameHold(frames: Int) {
        val id = currentFrame?.let { animationFrames.getOrNull(it) } ?: return
        session?.changeFrameHold(id, frames.coerceIn(0, MAX_HOLD).toUInt(), false)
        frameSlots = session?.animationSequence()?.map { it.toInt() }.orEmpty()
        playedSlots = session?.animationPlayedPlaces()?.map { it.toInt() }.orEmpty()
        holdVersion++
    }

    /** The hold's slider let go: the whole drag is one undo step. */
    fun endFrameHold() {
        val id = currentFrame?.let { animationFrames.getOrNull(it) } ?: return
        session?.changeFrameHold(id, frameHold().toUInt(), true)
        refresh()
    }

    fun togglePlaying() = if (playingFrame != null) stopPlaying() else play()

    private fun play() {
        val s = session ?: return
        val a = animation ?: return
        // the timeline's places that play, in order, each frame as often as it is held (the shared
        // core's): a background or foreground frame shows with each, never on its own
        val places = s.animationSequence().map { it.toInt() }
        val order = s.animationPlayedPlaces().map { it.toInt() }.filter { it in places.indices }
        if (order.isEmpty()) return
        animationSettingsOpen = false
        frameOptionsOpen = false
        playJob?.cancel()
        val played = synchronized(playLock) { ++playRound }
        playJob = viewModelScope.launch {
            var at = 0
            var step = 1
            // each frame on the beat, however long the one before took to show (#445)
            var due = android.os.SystemClock.uptimeMillis().toDouble()
            while (true) {
                val frame = places[order[at]]
                playingFrame = frame
                playingSlot = order[at]
                // off the main thread: it waits while the canvas draws a frame
                withContext(Dispatchers.Default) {
                    synchronized(playLock) { if (playRound == played) s.setPlayFrame(frame.toUInt()) }
                }
                val fps = (animation?.fps ?: a.fps).toInt().coerceAtLeast(1)
                due = io.github.artcraftandroid.procraft.core.animationNextDue(due, android.os.SystemClock.uptimeMillis().toDouble(), fps.toUInt())
                kotlinx.coroutines.delay((due - android.os.SystemClock.uptimeMillis()).toLong().coerceAtLeast(0L))
                // round again, turned back, or (a single pass) done
                val next = io.github.artcraftandroid.procraft.core.animationNextStep(a.playback, order.size.toUInt(), at.toUInt(), step) ?: break
                at = next.at.toInt()
                step = next.step
            }
            // a single pass ends on its last frame, still shown
        }
    }

    /** Held while a frame is put on the canvas to play, so one played late never lands after playing stops. */
    private val playLock = Any()
    /** Counted up each time playing starts or stops: a frame of a round that ended isn't shown. */
    private var playRound = 0

    fun stopPlaying() {
        playJob?.cancel()
        playJob = null
        if (playingFrame != null) {
            playingFrame = null
            playingSlot = null
            synchronized(playLock) {
                playRound++
                session?.setPlayFrame(null)
            }
        }
    }

    // ---- layers ----

    fun addLayer() = layerChange { if (it.addLayer() == 0uL) message = noRoom() }

    /** The kinds of layer the plugins on add: the Layers panel's + offers them beside a plain layer. */
    fun layerKinds(): List<io.github.artcraftandroid.procraft.core.PluginKind> = plugins.layerKinds()

    /** A new layer of a plugin's [kind] above the current one. */
    fun addPluginLayer(kind: String) = layerChange { if (it.addPluginLayer(kind) == 0uL) message = noRoom() }

    /** The filter layers the plugins on offer (interface 17): the Layers panel's + lists them. */
    fun layerFilters(): List<io.github.artcraftandroid.procraft.core.PluginLayerFilter> = plugins.layerFilters()

    /** A new filter layer running [id] above the current layer, its settings opened at once. */
    fun addFilterLayer(id: String) {
        var added = false
        layerChange {
            added = it.addFilterLayer(id) != 0uL
            if (!added) message = noRoom()
        }
        if (added) startFilterLayerSettings()
    }

    /** The current filter layer's settings ([l]'s, made current, if given) in its filter's panel, as an adjustment is open. */
    fun startFilterLayerSettings(l: LayerInfo? = null) {
        val s = session ?: return
        if (l != null) s.selectLayer(l.id)
        switchModes(ModeButton.Adjustment)
        if (panel == Panel.ADJUSTMENTS) panelFading = true
        panel = Panel.NONE
        if (!s.filterLayerSettings()) return
        adjustModesOpen = false
        liquifyPopup = 0
        readAdjust()
        refresh()
    }

    // no layer's pixels change, so the thumbnails stay (an artwork's hundreds would load again)
    fun selectLayer(id: ULong) {
        val s = session ?: return
        s.selectLayer(id)
        refreshChosen(s)
    }

    /**
     * After another layer is chosen, nothing else changed: the layers, the drawing assist and the
     * undo state read again; the reference windows, the time-lapse, the background and the colour
     * space stay as they were (their pictures don't change), so a choice made again and again in
     * the Layers panel reads no more than it must (#484). With Animation Assist on the frame shown
     * follows the choice: read in full.
     */
    private fun refreshChosen(s: CanvasSession) {
        if (animation != null) {
            refresh()
            return
        }
        failureWatch.poke()
        layers = s.layers()
        followMaskColour()
        if (guide != null) guide = s.guide()
        refreshFlags()
    }

    /**
     * [l]'s box tapped: it shows or hides, saying so in the notice band as measured ("Hide layer"), or, with a
     * layer shown alone, every layer shows again (the core decides and words it).
     */
    fun toggleVisible(l: LayerInfo) {
        var said: String? = null
        layerChange { said = it.tapVisibility(l.id) }
        said?.let { showDone(it) }
    }

    fun setLayerOpacity(l: LayerInfo, value: Float, done: Boolean) = layerChange(thumbs = false) { it.setLayerOpacity(l.id, value, done) }

    fun setBlend(l: LayerInfo, blend: UInt) = layerChange(thumbs = false) { it.setLayerBlend(l.id, blend) }

    fun previewBlend(owner: CanvasSession?, id: ULong, blend: UInt) {
        if (session === owner && owner?.previewLayerBlend(id, blend) == true) refresh()
    }

    fun finishBlend(owner: CanvasSession?) {
        if (owner?.finishLayerBlend() == true && session === owner) refresh()
    }

    fun toggleAlphaLock(l: LayerInfo) = layerChange(thumbs = false) { it.setLayerAlphaLock(l.id, !l.alphaLock) }

    /** A mask's layer; anything else itself. */
    fun ownerOf(l: LayerInfo): LayerInfo = if (l.kind == LayerType.MASK) layers.firstOrNull { it.id == l.parent } ?: l else l

    /** Whether [l] is somewhere inside group [group]. */
    fun isInside(l: LayerInfo, group: ULong): Boolean {
        var at = ownerOf(l).parent
        repeat(layers.size) {
            val id = at ?: return false
            if (id == group) return true
            at = layers.firstOrNull { it.id == id }?.parent
        }
        return false
    }

    /** Whether a closed group hides [l]'s row. */
    fun hidden(l: LayerInfo) = layers.any { it.kind == LayerType.GROUP && it.collapsed && isInside(l, it.id) }

    /** Layer [l]'s options menu, as the core lists it. */
    fun layerOptions(l: LayerInfo): List<io.github.artcraftandroid.procraft.core.LayerOptionRow> = session?.layerOptions(l.id).orEmpty()

    fun hasMask(l: LayerInfo) = layers.any { it.kind == LayerType.MASK && it.parent == l.id }

    /** The rows a drag of [l] takes along, it among them (the shared core decides). */
    fun movingWith(l: LayerInfo): Set<ULong> = session?.movingWith(l.id)?.toSet() ?: setOf(l.id)

    /**
     * Where layers brought in from elsewhere ([id] none), or layer [id] with what goes with it, land
     * if let go at window height [y], by the panel's [rows] where they are laid out; [held]: a row
     * held over long enough to go onto it (the shared core decides).
     */
    fun rowDrop(id: ULong?, rows: Map<ULong, androidx.compose.ui.geometry.Rect>, y: Float, held: ULong?): io.github.artcraftandroid.procraft.core.RowDrop =
        session?.rowDrop(id, shownRows(rows), y, held) ?: io.github.artcraftandroid.procraft.core.RowDrop.Stays

    /** The panel's [rows] where they are laid out (window pixels), as the shared core takes them. */
    fun shownRows(rows: Map<ULong, androidx.compose.ui.geometry.Rect>): List<io.github.artcraftandroid.procraft.core.ShownRow> =
        rows.map { (k, r) -> io.github.artcraftandroid.procraft.core.ShownRow(k, r.top, r.bottom) }

    /**
     * Layer [id] (with what goes with it) dragged in the layers panel, followed by the shared core:
     * told where its middle is each frame, it says where it lands, how far the other rows stand
     * aside to show it, and a row held over. None without a canvas.
     */
    fun dragRows(id: ULong): io.github.artcraftandroid.procraft.core.RowDragging? = session?.dragRows(id)

    /**
     * Moves [l] (with what goes with it) to [place], as [rowDrop] placed it; a chosen layer with
     * others picked takes them along, in their order (the shared core decides).
     */
    fun dropRow(l: LayerInfo, place: io.github.artcraftandroid.procraft.core.RowDrop) = layerChange(thumbs = false) { it.dropRow(l.id, place) }

    /**
     * Layers lifted out of the layers panel by a finger ([pointer]) that holds them while it goes
     * on, as the other hand goes to the gallery and opens another artwork, until it lets them go:
     * [bundle] holds them apart from the artwork they came from ([from], where they were the row
     * of [layer]). Shown as a row ([name], [thumbnail], [items] if several) held at [grab] from its
     * corner.
     */
    class HeldLayers(
        val bundle: io.github.artcraftandroid.procraft.core.LayerBundle,
        val layer: ULong,
        val from: File?,
        val pointer: androidx.compose.ui.input.pointer.PointerId,
        val name: String,
        val items: Int,
        val thumbnail: ImageBitmap?,
        val grab: Offset,
    )

    /** The layers held out of the panel, while a finger holds them. */
    var heldLayers by mutableStateOf<HeldLayers?>(null)
        private set

    /** Where the finger holding [heldLayers] is, in the window. */
    var heldLayersAt by mutableStateOf(Offset.Zero)
        private set

    /** Where each finger down is in the window, as the screen's root saw it last. */
    val fingersAt = HashMap<androidx.compose.ui.input.pointer.PointerId, Offset>()

    /** The layers panel's rows and its box in the window, while it is open: where held layers drop. */
    var layerRows: Map<ULong, androidx.compose.ui.geometry.Rect> = emptyMap()
    var layersBox: androidx.compose.ui.geometry.Rect? = null

    /**
     * Row [l] dragged out of the layers panel by finger [pointer], at [at] in the window with the
     * row's corner at [corner]: it and what a drag of it takes along (its mask, a group's layers,
     * the others chosen with it) are lifted out to be held.
     */
    fun liftLayers(l: LayerInfo, pointer: androidx.compose.ui.input.pointer.PointerId, at: Offset, corner: Offset) {
        val s = session ?: return
        if (heldLayers != null || modelOpen || l.kind == LayerType.MASK) return
        val bundle = runCatching { s.liftLayers(l.id) }.getOrNull() ?: return
        heldLayers = HeldLayers(bundle, l.id, artworkDir, pointer, bundle.name(), bundle.items().toInt(), thumbnails[l.id], at - corner)
        heldLayersAt = at
    }

    fun moveHeld(at: Offset) {
        heldLayersAt = at
    }

    /** Whether the layers held would land if let go now: over an artwork open on the canvas. */
    fun heldLands(): Boolean = heldLayers != null && screen == Screen.CANVAS && session != null && !modelOpen

    /**
     * The layers held let go at [at] in the window. Over a row of the layers panel they go next to
     * it (back among their own rows, moved there); over another artwork's canvas, above its current
     * layer, one ready to transform as a picture brought in is; over the canvas they came from,
     * copied to the top. Anywhere else (the gallery) they go nowhere. Brought into another artwork,
     * the import card shows the top one's name with its check as they land.
     */
    fun dropHeld(at: Offset) {
        val h = heldLayers ?: return
        heldLayers = null
        h.bundle.use { bundle ->
            val s = session ?: return
            if (!(screen == Screen.CANVAS && !modelOpen)) return
            val same = artworkDir != null && artworkDir == h.from
            val overRows = layersShown && layersBox?.contains(at) == true
            if (same && overRows) {
                val l = layers.firstOrNull { it.id == h.layer } ?: return
                dropRow(l, rowDrop(l.id, layerRows, at.y, null))
                return
            }
            val place = when {
                overRows -> io.github.artcraftandroid.procraft.core.LayerDrop.Row(rowDrop(null, layerRows, at.y, null))
                same -> io.github.artcraftandroid.procraft.core.LayerDrop.Top
                else -> io.github.artcraftandroid.procraft.core.LayerDrop.AboveCurrent
            }
            if (transforming) endTransform(true)
            if (runCatching { s.dropLayers(bundle, place) }.getOrNull() == null) {
                message = noRoom()
                return
            }
            refresh()
            if (layersShown) refreshThumbnails()
            if (!same) showBroughtIn(h.name)
            if (place == io.github.artcraftandroid.procraft.core.LayerDrop.AboveCurrent && h.items == 1) toggleTransform()
        }
    }

    /**
     * The import card over layers brought in from another artwork: [name] under "Importing", the
     * pie full with its check at once (they are in already), gone after a moment as an import's is.
     */
    private fun showBroughtIn(name: String) {
        if (importBusy || exportShown != null) return
        viewModelScope.launch { withImportCard(name) {} }
    }

    /** The layers held let go of where they can't land (the finger taken away by the system). */
    fun cancelHeld() {
        heldLayers?.bundle?.close()
        heldLayers = null
    }

    fun addMask(l: LayerInfo) = layerChange { if (it.addMask(l.id) == null && !hasMask(l)) message = noRoom() }

    fun combineDown(l: LayerInfo) = layerChange { it.combineDown(l.id) }

    fun ungroup(l: LayerInfo) = layerChange { it.ungroup(l.id) }

    fun flattenGroup(l: LayerInfo) = layerChange { it.flattenGroup(l.id) }

    fun toggleCollapsed(l: LayerInfo) = layerChange(thumbs = false) { it.setGroupCollapsed(l.id, !l.collapsed) }

    fun selectLayerContents(l: LayerInfo) {
        session?.selectLayerContents(l.id)
        refreshFlags()
    }

    fun copyLayerContents(l: LayerInfo) {
        clipboard = session?.copyLayerContents(l.id) ?: clipboard
        offerPaste()
    }

    fun fillLayer(l: LayerInfo) = layerChange { it.fillLayer(l.id) }

    fun invertLayer(l: LayerInfo) = layerChange { it.invertLayer(l.id) }

    fun toggleReference(l: LayerInfo) = layerChange(thumbs = false) { it.setLayerReference(l.id, !l.reference) }

    fun toggleClipped(l: LayerInfo) = layerChange(thumbs = false) { it.setLayerClipped(l.id, !l.clipped) }

    /** Locks or unlocks [l], saying so in the notice band as the core words it ("Lock layer", "Unlock Layer Group"). */
    fun toggleLocked(l: LayerInfo) {
        val on = !l.locked
        val said = session?.lockSaid(l.id, on) ?: return
        var done = false
        layerChange(thumbs = false) { done = it.setLayerLocked(l.id, on) }
        if (done) showDone(said)
    }

    fun duplicate(l: LayerInfo) = layerChange { if (it.duplicateLayer(l.id) == null) message = noRoom() }

    /** Delete on a locked layer's row, told about rather than done (as measured). */
    var lockedDeleteTold by mutableStateOf(false)

    fun delete(l: LayerInfo) {
        if (l.locked) {
            lockedDeleteTold = true
            return
        }
        layerChange { it.deleteLayer(l.id) }
    }

    fun mergeDown(l: LayerInfo) = layerChange { it.mergeDown(l.id) }

    fun mergeMask(l: LayerInfo) = layerChange { it.mergeMask(l.id) }

    /** Whether layers are picked to act on with the current one. */
    val anyPicked: Boolean get() = layers.any { it.picked }

    /** Picks layer [l] to act on with the current one, or unpicks it. */
    fun pickLayer(l: LayerInfo) = layerChange(thumbs = false) { it.pickLayer(l.id) }

    fun pickAllLayers() = layerChange(thumbs = false) { it.pickAllLayers() }

    fun groupPicked() = layerChange { it.groupPicked() }

    fun mergePicked() = layerChange { it.mergePicked() }

    /** Two rows pinched together: layers [a] and [b] and every one between merge into the lowest. */
    fun mergeBetween(a: ULong, b: ULong) = layerChange { it.mergeBetween(a, b) }

    fun duplicatePicked() = layerChange { if (!it.duplicatePicked()) message = noRoom() }

    fun deletePicked() = layerChange { it.deletePicked() }

    /** Whether the chosen layers include a locked one (Delete then removes nothing). */
    fun chosenLocked(): Boolean = session?.chosenLocked() == true

    /**
     * The current and picked layers each as a PNG in the cache, to share, with the export card (as
     * every export has: a failure was only in the log, the share never coming).
     */
    suspend fun chosenLayerFiles(): List<File> =
        withExportCard("The layers couldn't be exported.", what = "chosen layers as PNGs") { s ->
            withContext(Dispatchers.IO) {
                runCatching {
                    val folder = File(File(getApplication<Application>().cacheDir, "exports"), "layers").apply {
                        deleteRecursively()
                        mkdirs()
                    }
                    s.exportChosenPngs(folder.path).map { File(it) }
                }.onFailure { if (!exportCancelled) AppLog.e(TAG, "exporting layers", it) }.getOrNull()?.takeIf { it.isNotEmpty() }
            }
        }.orEmpty()

    fun clearCurrentLayer() {
        refresh()
        layers.firstOrNull { it.current }?.let {
            if (currentTakesChanges()) {
                clear(it)
                showDone("Layer cleared")
            }
        }
    }

    fun clear(l: LayerInfo) = layerChange {
        it.selectLayer(l.id)
        it.clearLayer()
    }

    fun rename(l: LayerInfo, name: String) = layerChange(thumbs = false) { it.renameLayer(l.id, name) }

    /** Moves a layer to `index` in the panel's top-first order. */
    fun moveTo(l: LayerInfo, index: Int) = layerChange(thumbs = false) {
        val fromBottom = (layers.size - 1 - index).coerceAtLeast(0)
        it.moveLayer(l.id, fromBottom.toUInt())
    }

    fun toggleBackground() = layerChange(thumbs = false) { it.setBackgroundVisible(!background.visible) }

    /** The Layers panel shows the colour panel, picking the background's colour. */
    var backgroundPicking by mutableStateOf(false)
        private set

    fun pickBackground() {
        backgroundPicking = true
        // from the Layers panel floating: the background's colours hang from the Layers button
        panel = Panel.LAYERS
    }

    /** The background's colour as 0xRRGGBB. */
    fun backgroundRgb(): Int {
        fun c(v: Float) = (v.coerceIn(0f, 1f) * 255f).roundToInt()
        return (c(background.r) shl 16) or (c(background.g) shl 8) or c(background.b)
    }

    /** Sets the background's colour, live while a picker moves; [done] makes the change one undo step. */
    fun setBackgroundRgb(rgb: Int, done: Boolean) {
        val s = session ?: return
        s.setBackgroundColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f, done)
        if (done) refresh() else background = s.background()
    }

    /** The background picker closes (its tick, or the panel going away): the colour is kept as one undo step. */
    fun endBackgroundPick() {
        if (!backgroundPicking) return
        backgroundPicking = false
        setBackgroundRgb(backgroundRgb(), done = true)
    }

    private fun layerChange(thumbs: Boolean = true, f: (CanvasSession) -> Any?) {
        val s = session ?: return
        f(s)
        refresh()
        if (thumbs && layersShown) refreshThumbnails()
    }

    /** Re-reads the layers and undo state from the session. */
    fun refresh() {
        val s = session ?: return
        // what this change may make fail (its save, a smudge the GPU has no memory for) is told
        failureWatch.poke()
        watchFill(s)
        refreshReference()
        recordFrame()
        // undo and redo keep a snapped shape as drawn first
        if (quickShape != null && s.quickshapeInfo() == null) {
            quickShape = null
            quickShapeEditing = false
        }
        layers = s.layers()
        followMaskColour()
        // drawing assist is the current layer's
        if (guide != null) guide = s.guide()
        background = s.background()
        // undoing may put the canvas back in another profile
        refreshCanvasSpace(s)
        refreshFlags()
        refreshAnimation()
    }

    private fun refreshFlags() {
        val info = session?.info() ?: return
        canUndo = info.canUndo
        canRedo = info.canRedo
        hasSelection = session?.hasSelection() ?: false
        refreshTakenBox()
    }

    /** Reads again the thumbnails of the layers whose pixels changed since theirs was read (or have none). */
    /** The layers' thumbnails drawn again, while the Layers panel shows (a floating one opening). */
    fun refreshThumbnailsShown() {
        if (layersShown) refreshThumbnails()
    }

    private fun refreshThumbnails() {
        val s = session ?: return
        viewModelScope.launch {
            val versions = withContext(Dispatchers.Default) { runCatching { s.layerVersions() }.getOrNull() } ?: return@launch
            if (session !== s) return@launch
            // one at a time, the current layer's first: read all at once, they queued for the
            // canvas together and the Layers panel waited for the last of them (#484)
            val current = layers.firstOrNull { it.current }?.id
            val stale = versions.filter { it.id !in thumbnails || thumbnailVersions[it.id] != it.version }
                .sortedBy { if (it.id == current) 0 else 1 }
            for (v in stale) {
                if (session !== s) return@launch
                readThumbnail(s, v.id, v.version)
            }
        }
    }

    /** Reads layer [id]'s thumbnail; [version], its pixels' version when asked (none: not known). */
    private fun loadThumbnail(id: ULong, version: ULong? = null) {
        val s = session ?: return
        viewModelScope.launch { readThumbnail(s, id, version) }
    }

    /** Reads layer [id]'s thumbnail from [s] off the main thread, and shows it (see [loadThumbnail]). */
    private suspend fun readThumbnail(s: CanvasSession, id: ULong, version: ULong?) {
        val image = withContext(Dispatchers.Default) {
            // one the core fails to read keeps the one shown, and goes in the log
            val t = try {
                s.layerThumbnail(id, THUMB_SIDE.toUInt())
            } catch (fault: io.github.artcraftandroid.procraft.core.InternalException) {
                AppLog.e("layers", "a layer's thumbnail failed in the core", fault)
                null
            }
            if (t == null || t.width == 0u || t.height == 0u || t.rgba.size < t.width.toInt() * t.height.toInt() * 4) return@withContext null
            val bitmap = io.github.artcraftandroid.procraft.ui.CanvasSpace.tag(Bitmap.createBitmap(t.width.toInt(), t.height.toInt(), Bitmap.Config.ARGB_8888))
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))
            bitmap.asImageBitmap()
        }
        if (image != null && session === s) {
            thumbnails[id] = image
            if (version != null) thumbnailVersions[id] = version else thumbnailVersions.remove(id)
        }
    }

    /** The canvas's (shared) touches changed the brush's size or opacity (Hover's): the sliders show it. */
    fun brushTouched() = readSliders()

    private fun readSliders() {
        val info = session?.info() ?: return
        size = info.size
        opacity = info.opacity
        readNotches()
    }

    override fun onCleared() {
        runCatching { systemClipboard?.removePrimaryClipChangedListener(clipChanged) }
        strokeSound.follow(null, false)
        saveNow()
        session?.stopAutosave()
        session = null
        pourThread.shutdown()
    }

    companion object {
        /** A finished export's check is drawn and shown this long before its card goes (ms, as measured). */
        const val EXPORT_DONE_MS = 450L

        /** What the replay and the export say when a frame isn't kept at all (not one this device can't decode). */
        const val TIME_LAPSE_MISSING = "Part of the time-lapse is missing from the artwork."

        /** How often the export card asks the core how far an export has come (ms). */
        private const val EXPORT_POLL_MS = 50L

        /** What is said when an export is asked while a cancelled one is still ending. */
        private const val EXPORT_STILL_ENDING = "The last export is still stopping. Try again in a moment."

        /** What is said when an export made no progress for two minutes and was given up on. */
        private const val EXPORT_STUCK = "The export stopped responding and was cancelled. Try again, or restart the app."

        /** How long an animated export opened from the gallery waits for its artwork's canvas (ms). */
        private const val CANVAS_WAIT_MS = 60_000L

        /**
         * The import card's pie: the copy in fills this share of it; while the file is read it
         * creeps on towards [IMPORT_CREEP_TO], this share of the way left each poll.
         */
        private const val IMPORT_COPY_SHARE = 0.6f

        /** Room left on the device past a file's size before it is copied in (bytes). */
        private const val COPY_ROOM_SPARE = 64L shl 20

        /** Told once when the device has no room for a file brought in. */
        private const val NO_ROOM_TO_IMPORT = "There isn't enough room on this device to import this file."
        private const val IMPORT_CREEP_TO = 0.95f

        private const val IMPORT_CREEP = 0.03f

        /** What a brush import stopped with Cancel says. */
        private const val IMPORT_CANCELLED = "Import cancelled. No brushes were added."

        /** A file's size as the import card shows it: "199 MB", "4.2 MB", "380 KB". */
        fun fileSize(bytes: Long): String {
            val mb = bytes / (1024.0 * 1024.0)
            return when {
                mb >= 10 -> "${kotlin.math.round(mb).toLong()} MB"
                mb >= 1 -> "${kotlin.math.round(mb * 10) / 10} MB"
                else -> "${maxOf(1L, kotlin.math.round(bytes / 1024.0).toLong())} KB"
            }
        }

        /** A model's turntable: its frame rate, and its sizes (720p, 1080p, 4K, Square). */
        const val TURNTABLE_FPS = 30
        val TURNTABLE_SIZES = listOf(1280 to 720, 1920 to 1080, 3840 to 2160, 1080 to 1080)

        /** Model files the gallery's Import opens to paint on. */
        val MODEL_EXTENSIONS = listOf("obj", "usdz", "usdc", "usda", "usd")

        /** The environment a model is lit by unless another is chosen (an asset in environments/). */
        const val DEFAULT_ENVIRONMENT = "mountain"

        /** The environments to light a model by, as the Lighting Studio lists them (assets in environments/). */
        val ENVIRONMENTS = listOf("studio", "coast", "auditorium", "city", "nightlife", "portside", "industrial", "sunrise", "beach", "mountain", "daytime")

        /** While the view settles, what is drawn over the canvas is moved this often (ms), and a little past its end (ns). */
        const val FRAME_MS = 16L
        const val SETTLE_MARGIN_NS = 50_000_000L

        /** The clone source's ring (points from its centre). */
        const val CLONE_PUCK_RADIUS_DP = 30f
        /** Each glitch kind's sliders as they start: its own two (diverge three), then the zoom. */
        val GLITCH_DEFAULTS = mapOf(
            GlitchKind.ARTIFACT to listOf(1f, 0.09f, 1f),
            GlitchKind.WAVE to listOf(0.2f, 0.3f, 1f),
            GlitchKind.SIGNAL to listOf(0.8f, 0.19f, 1f),
            GlitchKind.DIVERGE to listOf(0.98f, -0.5f, 0.85f, 0.5f),
        )
        const val BRUSH_CHANGES = "changes"
        /** Where earlier versions kept the library (now in a file). */
        const val BRUSH_LIBRARY = "library"
        /** How big the studio's Shape and Grain Source rows show their image (pixels across). */
        const val SOURCE_ROW_PX = 88
        /** And the landscape studio's square of it. */
        const val SOURCE_BOX_PX = 566
        /** Where earlier versions kept the brushes in use, each set's last choice and each brush's sliders. */
        const val BRUSH_CHOICES = "choices"

        /** And how many brushes of each shipped set the kept library had had the chance to hold. */
        const val BRUSHES_SEEN = "brushes_seen"
        const val MAX_CANVAS_EDGE = 16384
        /** How much smaller than fitted to the screen the canvas is while cropping. */
        /** The reference window: its first place and picture size, its limits, and how sharp and how often its canvas is read. */
        /**
         * The reference window's picture before an artwork gives it its first size (see `referenceWindowFirstSize`), and how
         * far above the screen's bottom its top first is, whatever the canvas's shape: where a screen-shaped canvas's (532
         * tall with its bars) has it, 50 above the bottom.
         */
        const val REFERENCE_WIDTH_DP = 350f
        const val REFERENCE_HEIGHT_DP = 423f
        const val REFERENCE_TOP_DP = 582f
        const val REFERENCE_INTERVAL_MS = 300L
        /** How far down and right of the window it is opened from another Reference window opens (dp). */
        const val REFERENCE_STEP_DP = 24f

        /** The window the eyedropper shows (magnified twice), dp across. */
        const val PICK_WINDOW_DP = 54f
        const val RIGHT_HANDED = "right_handed"
        const val COLOR_MODE = "color_mode"
        const val COLOUR_MODEL = "colour_model"

        /** How often a brush cursor reads its size again, ms. */
        const val CURSOR_REREAD_MS = 100L

        /** While a hovering cursor fades in, it is shown again this often though no moves come, ms. */
        const val CURSOR_FADE_STEP_MS = 16L

        /** A hover's cursor has faded in by this long after it began (the core's fade, a little over), ms. */
        const val CURSOR_FADE_MS = 300L

        /** The hover fill's stamp is made at most this many pixels across (larger, it is drawn bigger). */
        const val CURSOR_FILL_MOST = 256

        /** A hover fill whose stamp is nowhere stronger than this (of 255) is too faint to see. */
        const val CURSOR_FILL_FAINTEST = 8
        const val ACTIONS_TAB = "actions_tab"
        const val STUDIO_TAB = "studio_tab"
        const val PAD_3D = "pad_3d_preview"
        const val RAPID_UNDO_DELAY = "rapid_undo_delay"
        const val LIGHT_INTERFACE = "light_interface"
        const val BRUSH_CURSOR = "brush_cursor"
        const val CURSOR_SHOWS = "cursor_shows"
        const val CURSOR_STYLE = "cursor_style"
        const val BRUSH_ON_SCREEN = "brush_on_screen"
        const val PROJECT_CANVAS = "project_canvas"
        const val PALETTE_CARDS = "palette_cards"
        const val COLOR_HISTORY_SHOWN = "color_history_shown"
        const val ORIENTATION_MEMORY = "orientation_memory"
        const val FIT_INSIDE = "fit_inside"
        const val NO_TIME_LAPSE = "no_time_lapse"
        const val SIMPLIFIED_UNDOS = "simplified_undos"
        const val KEEP_OFF_CANVAS = "keep_off_canvas"

        /** The picture of the canvas the gallery zooms out of, at most this many pixels on a side. */
        const val CLOSING_PICTURE_SIDE = 768
        const val COLOR_NAMES = "color_names"
        const val FEEDBACK_SOUNDS = "feedback_sounds"
        const val SINGLE_TOUCH_COMPANION = "single_touch_companion"
        const val TAP_ASSISTANCE = "tap_assistance"

        /** Wide Color: Display P3 canvases show in wide colour where the screen takes it (see [wideColorByDefault]). */
        const val WIDE_COLOR = "wide_color"

        /** The version whose start last said the 32-bit build isn't the one for this tablet. */
        const val WRONG_BUILD_SAID = "wrong_build_said"

        /**
         * The layered package's file extensions, and their names in the Share lists: ours, and the
         * other app's (the same package, so either opens in both). Files are told apart by what is
         * in them, so `.pcraft` ones from before and other apps' `.procraft` zips still open.
         */
        const val OWN_EXTENSION = "procraft"
        const val OWN_LABEL = "ProCraft"
        private const val MODEL_REFERENCE_PIXELS = 720
        private const val SELECTION_X_RAY = "selection_x_ray"
        const val PACKAGE_EXTENSION = "procreate"

        /** Brush and brush set files, as other painting apps share them. */
        const val BRUSH_EXTENSION = "brush"
        const val BRUSH_SET_EXTENSION = "brushset"
        const val BRUSH_LIBRARY_EXTENSION = "brushlibrary"
        /** Other apps' brush files: Photoshop's, GIMP's brushes, pipes and generated brushes, Krita's presets and bundles, Clip Studio's sub tools and their groups. */
        val OTHER_BRUSH_EXTENSIONS = listOf("abr", "gbr", "gih", "vbr", "kpp", "bundle", "sut", "sutg")
        val PACKAGE_LABEL = PACKAGE_EXTENSION.replaceFirstChar(Char::titlecase)

        /** Several artworks shared as one PDF from the gallery itself (not a stack) are named so. */
        const val GROUP_NAME = "Artworks"

        /** What the gallery's Share offers, in order: still pictures, then animations. */
        val SHARE_FORMATS = listOf(OWN_LABEL, PACKAGE_LABEL, "PSD", "PDF", "JPEG", "PNG", "TIFF") + Animated.entries.map { it.title }

        /** How often, and for how long at most, opening waits for the canvas's first frame, milliseconds. */
        const val CANVAS_POLL_MS = 32L
        const val CANVAS_DRAWN_LIMIT_MS = 15_000L

        /** How often the open artwork's autosave is asked whether it failed. */
        const val SAVE_FAILURE_POLL_MS = 3_000L

        /** How near a slider value is on a notch (and is pulled onto it), and the most a slider takes. */
        const val NOTCH_NEAR = 0.04f

        /** The least time between two colour names while the colour keeps changing, milliseconds. */
        const val COLOR_NAME_GAP_MS = 150L

        /** How often an open artwork is saved when it has changed, milliseconds. */
        const val SPEED_DISTANCE = "speed_distance"

        /** What an artwork dragged out of the gallery becomes (an index into [DRAG_FORMATS]), and a picture's format when one is wanted. */
        const val DRAG_FORMAT = "drag_format"
        const val DRAG_IMAGE_FORMAT = "drag_image_format"
        val DRAG_FORMATS = listOf(OWN_LABEL, "PSD", "JPEG", "PNG", "TIFF")
        val DRAG_IMAGE_FORMATS = listOf("JPEG", "PNG", "TIFF")
        /** The QuickMenu's buttons as kept before there were several menus (read once, into the first). */
        const val QUICK_MENU = "quick_menu"
        const val QUICK_MENUS = "quick_menus"
        const val PEN_BUTTONS = "pen_buttons"
        const val QUICK_MENU_ACTIVE = "quick_menu_active"
        /** A press of □ this short, used by nothing, is a tap. */
        const val MODIFY_TAP_MS = 500L
        const val PRESETS = "presets"
        const val CUSTOM_LAST = "custom_last"
        const val INPUT_STABILIZATION = "input_stabilization"
        const val INPUT_MOTION = "input_motion_filtering"
        const val INPUT_EXPRESSION = "input_motion_expression"
        const val INPUT_PRESSURE_SMOOTHING = "input_pressure_smoothing"
        const val INPUT_CURVE = "input_pressure_curve"
        const val INPUT_TIP_ATTACHED = "input_tip_attached"
        /** Frames a second an animation plays at (Animation Assist's own when it is on). */
        const val ANIMATION_FPS = 15
        /** The timeline's frame pictures' longest side, pixels; a frame's longest hold. */
        const val FRAME_THUMB_SIDE = 96
        const val MAX_HOLD = 60
        /**
         * A frame's picture the core has none of yet is asked for again this soon, twice as long
         * after each time up to the most, and given up on after the last (a canvas that never draws).
         */
        const val FRAME_THUMB_AGAIN_MS = 100L
        const val FRAME_THUMB_AGAIN_MOST_MS = 1000L
        const val FRAME_THUMB_GIVE_UP_MS = 120_000L
        /** A Web Ready animation's longest side, pixels. */
        const val WEB_READY_SIDE = 480
        /** An animated video's longest side at most, pixels. */
        const val MAX_VIDEO_SIDE = 4096
        const val RAPID_UNDO_MIN_S = 0.1f
        const val RAPID_UNDO_MAX_S = 1.5f
        const val SELECTION_VISIBILITY = "selection_visibility"
        /** The largest side a picture brought in is decoded at (pixels). */
        const val MAX_PICTURE = 4096
        /** How long a stroke is held still to snap (milliseconds), how still (points), and how near a handle a touch takes it. */
        const val QUICKSHAPE_MS = 650L
        const val QUICKSHAPE_STILL_DP = 6f
        const val QUICKSHAPE_REACH_DP = 30f

        /** The drawing pad's colours (0xRRGGBB), the white one, and its background's grey. */
        val PAD_COLORS = listOf(0xF83045, 0xFCBD03, 0x85D921, 0x2BB5E6, 0x4956A5, 0xDA3D92, 0xFFFFFF, 0x000000)
        const val PAD_WHITE = 6
        const val PAD_BLACK = 7
        const val PAD_BACK = 31f / 255f
        /** With the light interface the pad is light and paints in black. */
        const val PAD_BACK_LIGHT = 243f / 255f
        /** How long after a studio control stops moving its sample stroke is drawn again (milliseconds). */
        const val STUDIO_PREVIEW_DELAY_MS = 60L
        /** The first colour: a saturated blue. */
        const val DEFAULT_HUE = 0.59f
        /** Where earlier versions kept the colours (now in the core's file): read once, to carry them over. */
        const val KEPT_HUE = "colour.hue"
        const val KEPT_SATURATION = "colour.saturation"
        const val KEPT_BRIGHTNESS = "colour.brightness"
        const val KEPT_MASK_HUE = "colour.mask.hue"
        const val KEPT_MASK_SATURATION = "colour.mask.saturation"
        const val KEPT_MASK_BRIGHTNESS = "colour.mask.brightness"
        /** Layer thumbnails are read at about the size they show (93 dp at 2 px a dp). */
        const val THUMB_SIDE = 192
        const val HISTORY_SIZE = 10
        private const val TRANSFORM_KIND = "kind"
        private const val INTERPOLATION = "interpolation"
        private const val MAGNETICS = "magnetics"
        private const val SNAPPING = "snapping"
        private const val SNAP_DISTANCE = "snapDistance"
        private const val SNAP_VELOCITY = "snapVelocity"
        private const val ADVANCED_MESH = "advancedMesh"
        private const val SELECTION_KIND = "selectionKind"
        private const val COLOR_FILL = "selectionColorFill"
        private const val SELECTION_THRESHOLD = "selectionThreshold"
        private const val DROP_THRESHOLD = "dropThreshold"

        /** How long a widget's tap waits for the window to be measured before opening anyway. */
        private const val WINDOW_WAIT_MS = 3000L
        private const val RECOLOR_THRESHOLD = "recolorThreshold"

        /** What undo and redo call a Recolor fill. */

        /** A video's frames come in at Animation Assist's starting frame rate unless it is on. */
        private const val DEFAULT_FPS = 15
        /** The most frames a video brings in. */
        private const val MAX_VIDEO_FRAMES = 999

        /** A PDF's pages come in at this resolution, their long side at most [PDF_MOST_SIDE] pixels. */
        private const val PDF_DPI = 300f
        private const val PDF_MOST_SIDE = 4096

        /** How long the band offers Continue filling after a drop. */
        private const val DROP_BAND_MS = 2_500L
        /** How long a fill being finished by a plugin goes unmentioned. */
        private const val FILL_SAYS_MS = 500L

        fun hsvToRgb(h: Float, s: Float, v: Float): Int {
            val hsv = floatArrayOf((h * 360f) % 360f, s, v)
            return android.graphics.Color.HSVToColor(hsv) and 0xFFFFFF
        }
    }
}

/** The curves channel a tap on row [row] of [channels] chooses: Gamma, Red, Green, Blue, and Alpha when there are five. */
internal fun curveChannelChosen(row: Int, channels: Int): Int = row.coerceIn(0, (channels - 1).coerceAtLeast(0))
