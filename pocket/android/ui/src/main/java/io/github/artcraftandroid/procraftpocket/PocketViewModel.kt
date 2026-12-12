package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.unit.dp
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.canvas.PENDING_BRUSH_FOLDER
import io.github.artcraftandroid.procraft.canvas.dropUnreadPendingBrushFiles
import io.github.artcraftandroid.procraft.canvas.keepPendingBrushFile
import io.github.artcraftandroid.procraft.canvas.keptOfSecond
import io.github.artcraftandroid.procraft.canvas.putBackPendingBrushFile
import io.github.artcraftandroid.procraft.canvas.takePendingBrushFile
import io.github.artcraftandroid.procraft.canvas.secondRgbOf
import io.github.artcraftandroid.procraft.core.Interpolation
import io.github.artcraftandroid.procraft.core.GuideSettings
import io.github.artcraftandroid.procraft.core.AnimationSettings
import io.github.artcraftandroid.procraft.core.ArtworkStore
import io.github.artcraftandroid.procraft.core.animationNextDue
import io.github.artcraftandroid.procraft.core.animationNextStep
import io.github.artcraftandroid.procraft.core.CanvasPreset
import io.github.artcraftandroid.procraft.core.BarsStep
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.Gradients
import io.github.artcraftandroid.procraft.core.CropShown
import io.github.artcraftandroid.procraft.core.GuideInfo
import io.github.artcraftandroid.procraft.core.GuideType
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.ToolKind
import io.github.artcraftandroid.procraft.core.TransformBox
import io.github.artcraftandroid.procraft.core.TransformHandle
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.core.addSystemTextFonts
import io.github.artcraftandroid.procraft.core.autoBarsStep
import io.github.artcraftandroid.procraft.core.convertColor
import io.github.artcraftandroid.procraft.core.presetHeight
import io.github.artcraftandroid.procraft.core.presetWidth
import io.github.artcraftandroid.procraft.core.saveFailureToTell
import io.github.artcraftandroid.procraft.core.textBox
import io.github.artcraftandroid.procraft.core.textStyleFaces
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** The eyedropper's ring at window pixel ([x], [y]), with the colour under it (0xRRGGBB) once read. */
data class PickRing(val x: Float, val y: Float, val rgb: Int?)

/** What is open over the canvas: one panel at a time, as on the phone. */
enum class Panel { Brushes, Studio, Layers, Colours, Adjustments, Selection, Transform, Actions }

/**
 * Pocket's state: the gallery of the artworks in the app's own folder, the artwork open on the
 * canvas (which outlives configuration changes), and what the interface shows over it. What the
 * canvas does is the core's: this only forwards and reads it back.
 */
class PocketViewModel(app: Application) : AndroidViewModel(app) {
    // (a stack emptied stays, "0 artworks", as the phone keeps it)
    private val store = ArtworkStore.openKeepingEmptyStacks(File(app.filesDir, "artworks").path)
    private val prefs = PocketPrefs(app)

    /** Where the brush libraries are kept. */
    private val brushesDir = File(app.filesDir, "brushes").path

    var screen by mutableStateOf<PocketScreen>(PocketScreen.Gallery)
        private set

    var items by mutableStateOf<List<GalleryItem>>(emptyList())
        private set

    /** Clone is open: the cluster's Paint button shows its glyph, lit. */
    var cloning by mutableStateOf(false)

    /** The stack the gallery shows the artworks of (a tap on its cell); none: the gallery itself. */
    var openStack by mutableStateOf<GalleryItem?>(null)
        private set

    /** What the gallery lists: the open stack's artworks, or the gallery's own. */
    private fun listed(): List<GalleryItem> {
        val stack = openStack ?: return galleryItems(store.list(null))
        // a stack emptied stays open, showing none (the phone keeps it); one gone itself: the gallery's own
        if (File(stack.dir).isDirectory) return galleryItems(store.list(stack.dir))
        openStack = null
        return galleryItems(store.list(null))
    }

    /** New artworks go in the open stack, as the gallery shows them. */
    private fun newFolder(): String = store.newFolder(openStack?.dir)

    /** The open artwork's session, while [screen] is the canvas. */
    var session by mutableStateOf<CanvasSession?>(null)
        private set

    /** Opening or making an artwork: further taps wait. */
    var busy by mutableStateOf(false)
        private set

    /** The light interface (Actions › Prefs); off, the interface is dark. */
    var lightInterface by mutableStateOf(prefs.lightInterface)
        private set

    /** The side bar's lower slider shows (Actions › Prefs). */
    var pressureSlider by mutableStateOf(prefs.pressureSlider)
        private set

    var rightHanded by mutableStateOf(prefs.rightHanded)
        private set

    /** Project canvas (Actions › Prefs): the artwork alone on a second display while one is connected. */
    var projectCanvas by mutableStateOf(prefs.projectCanvas)
        private set

    /** Brush cursor (Actions › Prefs): the brush's outline under the finger while it paints. */
    var brushCursor by mutableStateOf(prefs.brushCursor)
        private set

    /** Where the brush cursor shows, while it does. */
    var cursor by mutableStateOf<BrushCursorAt?>(null)
        private set

    /** The panel open over the canvas, if any. */
    var panel by mutableStateOf<Panel?>(null)
        private set

    /** The tool cluster shows both rows. */
    var clusterExpanded by mutableStateOf(false)

    /** The message bar's words (a bold verb, then what it did), while it shows. */
    var message by mutableStateOf<Pair<String, String>?>(null)
        private set

    /** The notice over either screen (see [NoticeCard]): a save or the graphics gone wrong, while it shows. */
    var notice by mutableStateOf<Notice?>(null)
        private set
    private var notices = 0L

    /** Tells [words] in the notice, in place of any there. */
    fun tell(words: String) {
        notice = Notice(words, ++notices)
    }

    /** The notice [n] has been read (or tapped away). */
    fun noticeGone(n: Notice) {
        if (notice == n) notice = null
    }

    /** Bumped whenever the canvas changes in a way the interface reads back (tool, brush, layers, colour). */
    var revision by mutableIntStateOf(0)
        private set

    /** Bumped after every touch on the canvas: what sits on it in window pixels (the pucks) is placed again. */
    var viewTick by mutableIntStateOf(0)
        private set

    /**
     * The brush colour, the masks' and the second colour: one store for the app, the full
     * interface's too (the core's, in the app's `colour` file), so a switch between the two keeps
     * them, and so does the next start. Each canvas opens on them; a change is kept as it is heard of.
     */
    private val keptColours = io.github.artcraftandroid.procraft.core.KeptColours.shared(File(app.filesDir, "colour").path)

    /** The brush colour (0xRRGGBB) the open canvas was given, or last kept with: a change from it is kept. */
    private var keptRgb = -1

    private var secondaryState by mutableIntStateOf(secondRgbOf(keptColours.second()))

    /** The secondary colour (0xRRGGBB), the swatch beside the colour in use; kept with the others. */
    var secondary: Int
        get() = secondaryState
        set(v) {
            secondaryState = v
            keptColours.keepSecond(keptOfSecond(v))
        }

    /** The new-canvas sheet is open over the gallery. */
    var newCanvasOpen by mutableStateOf(false)

    /** Canvas presets made in the custom canvas editor (after the standard ones), and the editor open. */
    private val presetStore = PresetStore(app)
    var userPresets by mutableStateOf(presetStore.presets())
        private set
    var customCanvasOpen by mutableStateOf(false)
        private set

    /** The new-canvas sheet's +: the custom canvas editor. */
    fun openCustomCanvas() {
        customCanvasOpen = true
    }

    /** The editor's Cancel: back to the gallery, the new-canvas sheet closed too. */
    fun closeCustomCanvas() {
        customCanvasOpen = false
        newCanvasOpen = false
    }

    /** What the editor opens with: the last canvas made in it. */
    fun customCanvasStart(): CanvasPreset = presetStore.start()

    /** The editor's Done: [p] kept as a preset at the end of the list, and made into an artwork (its background, profile and time-lapse settings too). */
    fun finishCustomCanvas(p: CanvasPreset) {
        closeCustomCanvas()
        userPresets = userPresets + p
        presetStore.keep(userPresets, p)
        val bg = p.background.toInt()
        val rgb = listOf(((bg shr 16) and 255) / 255f, ((bg shr 8) and 255) / 255f, (bg and 255) / 255f)
        start(then = { timeLapse.setSettings(io.github.artcraftandroid.procraft.core.TimeLapseSettings(p.timeLapseResolution, p.timeLapseQuality, p.timeLapseHevc)) }) {
            val dir = newFolder()
            val s = CanvasSession.newCustom(presetWidth(p).coerceAtLeast(1u), presetHeight(p).coerceAtLeast(1u), p.dpi, rgb, !p.backgroundHidden, "Untitled Artwork")
            s.setNewProfile(p.profile)
            s to dir
        }
    }

    private var messageJob: Job? = null

    /** The artwork's Reference window (Actions › Canvas › Reference). */
    val reference = PocketReference(viewModelScope, app)

    /** The artwork's time-lapse, and its replay open over everything (Actions › Video). */
    val timeLapse = PocketTimeLapse(viewModelScope)

    /** Actions › Share: the exports of the open artwork and what is open of them. */
    val exports = PocketExports(viewModelScope, app) { bold, rest -> say(bold, rest) }
    var replaying by mutableStateOf(false)

    /** Text being edited (Add text, a text layer's Edit Text), its edit menu and Edit style's sheet. */
    val text = PocketTextEdit(viewModelScope, app).also { t ->
        t.ended = { changed() }
        t.said = { bold, rest -> say(bold, rest) }
    }

    /** The palettes, kept by the shared core (Colours › Palettes). */
    val palettes = PocketPaletteStore(viewModelScope, app) { bold, rest -> say(bold, rest) }

    /** The gradients Gradient Map maps by, kept as the tablet keeps them. */
    val gradients: Gradients = Gradients.open(File(app.filesDir, "gradients.json").path)

    /** The colours painted with lately, newest first (Colours › History), kept as the tablet keeps them. */
    val colourHistory: io.github.artcraftandroid.procraft.core.ColourHistory =
        io.github.artcraftandroid.procraft.core.ColourHistory.open(File(app.filesDir, "colour-history.json").path)
    var history by mutableStateOf(colourHistory.colours().map { it.toInt() })
        private set

    /** History's Clear: the row empties at once. */
    fun clearHistory() {
        colourHistory.clear()
        history = emptyList()
    }

    /** A colour chosen where choosing counts as using it (the onion skins', a gradient stop's): to History's front. */
    fun usedColour(rgb: Int) {
        colourHistory.used((rgb and 0xFFFFFF).toUInt())
        history = colourHistory.colours().map { it.toInt() }
    }

    /** The menu open over everything, if any, and the alert asking before something goes. */
    var menu by mutableStateOf<MenuShown?>(null)
    var alert by mutableStateOf<AlertShown?>(null)

    /** Makes 0xRRGGBB the colour painted with. */
    fun useColour(rgb: Int) {
        val s = session ?: return
        s.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f)
        changed()
    }

    /** Completed once the canvas's view has let the open session's window go. */
    private var released = CompletableDeferred<Unit>()

    init {
        // where imported colour profiles are kept
        io.github.artcraftandroid.procraft.core.setProfileFolder(File(app.filesDir, "icc").path)
        refresh()
    }

    fun refresh() {
        viewModelScope.launch {
            items = withContext(Dispatchers.IO) { listed() }
        }
    }

    fun changeLightInterface(on: Boolean) {
        lightInterface = on
        prefs.lightInterface = on
        session?.setLightInterface(on)
    }

    fun changePressureSlider(on: Boolean) {
        pressureSlider = on
        prefs.pressureSlider = on
        session?.setFingerPressure(on)
    }

    fun changeRightHanded(on: Boolean) {
        rightHanded = on
        prefs.rightHanded = on
    }

    fun changeProjectCanvas(on: Boolean) {
        projectCanvas = on
        prefs.projectCanvas = on
    }

    fun changeBrushCursor(on: Boolean) {
        brushCursor = on
        prefs.brushCursor = on
        if (!on && cursor != null) {
            cursor = null
            sendCursor(1f)
        }
    }

    /**
     * A finger at window pixel (x, y) painting a stamp [radius] across on the screen (none: not
     * painting, or gone), on a screen of [density] pixels a dp.
     */
    fun showCursor(x: Float, y: Float, radius: Float?, density: Float = 1f) {
        val now = brushCursorAt(brushCursor, x, y, radius)
        // the brush's own outline, traced once as a stroke begins (the brush can't change mid-stroke)
        if (now != null && cursor == null) cursorShape = runCatching { session?.brushOutline() }.getOrNull().orEmpty()
        if (now == cursor) return
        cursor = now
        sendCursor(density)
    }

    /**
     * The cursor as it now is, drawn by the canvas's own frames (the interface can't read the
     * canvas's surface): its line takes 1 - v² of the paint under it, so it shows over any paint.
     */
    private fun sendCursor(density: Float) {
        val outline = brushCursorOutline(cursor, cursorShape)
        runCatching { session?.setCursorOutline(outline, BrushCursorLine.Width.value * density) }
    }

    /** QuickMenu (Actions › Prefs): a finger's double tap on the canvas opens it. */
    var quickMenu by mutableStateOf(prefs.quickMenu)
        private set

    fun changeQuickMenu(on: Boolean) {
        quickMenu = on
        prefs.quickMenu = on
        if (!on) quick.close()
    }

    /** QuickMenu's menus (kept as the shared core keeps them) and what is open of them over the canvas. */
    val quick = PocketQuick(prefs.quickMenus, prefs.quickMenuActive, { saved, active ->
        prefs.quickMenus = saved
        prefs.quickMenuActive = active
    })

    /** A finger's double tap on the canvas: QuickMenu opens, when it is on. */
    fun openQuickMenu() {
        if (!quickMenu || session == null) return
        quick.openMenu()
    }

    /** An adjustment a QuickMenu button asked for: the Adjustments panel opens it at once. */
    var adjustAsked by mutableStateOf<io.github.artcraftandroid.procraft.core.Adjustment?>(null)

    /** Runs QuickMenu's button [slot] and closes it: its brush given to the tool, else its action ([runQuick]). */
    fun runQuickSlot(slot: Int) {
        val menu = quick.menu ?: return
        val a = menu.slots.getOrNull(slot) ?: return
        val key = menu.brushes.getOrElse(slot) { 0uL }
        quick.close()
        val s = session ?: return
        if (a == io.github.artcraftandroid.procraft.core.QuickAction.BRUSHES && key != 0uL) {
            val b = s.quickBrush(key)
            if (b != null && chooseBrush(s, quickKept, b.set, b.index)) {
                changed()
                return
            }
        }
        runQuick(a)
    }

    /** What QuickMenu's button [slot] says: the brush's name when it is set to one still in the library, else its action's (none for No Action). */
    fun quickSlotLabel(slot: Int): String {
        val menu = quick.menu ?: return ""
        val a = menu.slots.getOrNull(slot) ?: return ""
        val key = menu.brushes.getOrElse(slot) { 0uL }
        if (a == io.github.artcraftandroid.procraft.core.QuickAction.BRUSHES && key != 0uL) {
            session?.quickBrush(key)?.let { return it.name }
        }
        return quickButtonLabel(a)
    }

    /** Set Action's pick of brush [index] of set [set]: the button keeps its key (the library follows it about). */
    fun pickQuickBrush(set: Int, index: Int) {
        val key = session?.quickBrushKey(set.toUInt(), index.toUInt()) ?: 0uL
        if (key == 0uL) quick.closeSetAction() else quick.pick(io.github.artcraftandroid.procraft.core.QuickAction.BRUSHES, key)
    }

    /** What QuickMenu's buttons go back to: the brush before, the onion skin frames before they were turned off. */
    val quickKept = QuickKept()

    /** A brush chosen in the library: the one before kept for Previous brush. */
    fun selectBrush(set: UInt, index: UInt): Boolean = session?.let { chooseBrush(it, quickKept, set, index) } == true

    /** Layer opacity's button: the Layers sheet opens on this layer's opacity. */
    var opacityAsked by mutableStateOf<ULong?>(null)

    /** QuickShape on a stroke held still (QuickMenu's "QuickShape" turns it off and on); on at first. */
    var quickShapeHold by mutableStateOf(prefs.quickShapeHold)
        private set

    /** Does what QuickMenu's button set to [a] does (QuickMenu closed). What Pocket has no feature for yet does nothing (DEVIATIONS). */
    fun runQuick(a: io.github.artcraftandroid.procraft.core.QuickAction) {
        quick.close()
        val s = session ?: return
        val current = { s.layers().firstOrNull { it.current } }
        val run = quickRun(a)
        when (val after = quickCommand(run, s, quickKept) { now, mask -> colourHistory.swapPrevious(now, mask) }) {
            QuickAfter.Nothing -> Unit
            QuickAfter.Changed -> { changed(); return }
            QuickAfter.ViewSettles -> { followView(); return }
            QuickAfter.PickNext -> return
            QuickAfter.Frame -> { stopPlaying(); frameOptionsOpen = false; changed(); return }
            is QuickAfter.Opacity -> { opacityAsked = after.id; open(Panel.Layers); return }
            // the message bar, as an undo says its step: "Solo visibility" then "on"
            is QuickAfter.Told -> { say(after.words.substringBeforeLast(' '), after.words.substringAfterLast(' ')); changed(); return }
            QuickAfter.PaintColour -> { open(null); changed(); return }
            QuickAfter.ShapeHold -> {
                quickShapeHold = !quickShapeHold
                prefs.quickShapeHold = quickShapeHold
                applyTouches(s)
                return
            }
        }
        when (run) {
            QuickRun.NewLayer -> s.addLayer()
            QuickRun.FlipHorizontal -> s.flipCanvas(true)
            QuickRun.FlipVertical -> s.flipCanvas(false)
            QuickRun.ClearLayer -> s.clearLayer()
            QuickRun.MergeDown -> current()?.let { s.mergeDown(it.id) }
            QuickRun.DuplicateLayer -> current()?.let { s.duplicateLayer(it.id) }
            QuickRun.DeleteLayer -> current()?.let { s.deleteLayer(it.id) }
            QuickRun.LayerVisibility -> current()?.let { s.setLayerVisible(it.id, !it.visible) }
            QuickRun.Copy -> { copy(); return }
            QuickRun.CopyCanvas -> { copyAll(); return }
            QuickRun.Cut -> { cut(); return }
            QuickRun.Paste -> { paste(); return }
            QuickRun.Clipboard -> copyPasteOpen = true
            QuickRun.Undo -> { undo(); return }
            QuickRun.Redo -> { redo(); return }
            QuickRun.Paint -> { tapTool(ToolKind.PAINT); return }
            QuickRun.Smudge -> { tapTool(ToolKind.SMUDGE); return }
            QuickRun.Erase -> { tapTool(ToolKind.ERASE); return }
            QuickRun.Brushes -> { open(Panel.Brushes); return }
            QuickRun.Layers -> { open(Panel.Layers); return }
            QuickRun.Colours -> { open(Panel.Colours); return }
            QuickRun.Adjustments -> { open(Panel.Adjustments); return }
            QuickRun.Selection -> { open(Panel.Selection); return }
            QuickRun.Transform -> { open(Panel.Transform); return }
            QuickRun.Adjustment -> {
                adjustAsked = quickAdjustment(a) { io.github.artcraftandroid.procraft.core.quickActionAdjustment(it) }
                open(Panel.Adjustments)
                return
            }
            QuickRun.AddText -> { addText(); return }
            QuickRun.PressureSlider -> { changePressureSlider(!pressureSlider); return }
            QuickRun.ProjectCanvas -> { changeProjectCanvas(!projectCanvas); return }
            QuickRun.Reference -> { reference.changeOn(!reference.on); return }
            QuickRun.AnimationAssist -> { setAnimationAssist(animation == null || animation?.pages == true); return }
            QuickRun.PageAssist -> { setPageAssist(animation?.pages != true); return }
            QuickRun.FullScreen -> barsHidden = !barsHidden
            QuickRun.BrushScaling -> changeBrushScaling(!brushOnScreen)
            QuickRun.Guide2d -> { toggleGuideKind(GuideType.GRID); return }
            QuickRun.GuideIsometric -> { toggleGuideKind(GuideType.ISOMETRIC); return }
            QuickRun.GuidePerspective -> { toggleGuideKind(GuideType.PERSPECTIVE); return }
            QuickRun.GuideSymmetry -> { toggleGuideKind(GuideType.SYMMETRY); return }
            // done above by the shared core's commands (nothing to do: no layer, frame or brush before)
            else -> return
        }
        changed()
    }

    /** A guide's visibility button: the Drawing Guide on as [kind], or off if it already is that. */
    private fun toggleGuideKind(kind: GuideType) {
        val s = session ?: return
        val g = s.guide()
        if (g.on && g.kind == kind) return setGuideOn(false)
        if (!g.on) setGuideOn(true)
        chooseGuideKind(kind)
    }

    /** The brush cursor's shape: the brush's own outline (none for the round tip: a circle). */
    var cursorShape by mutableStateOf<List<List<Float>>>(emptyList())
        private set

    /** Opens [p], or closes it when it is open: one panel at a time. */
    fun toggle(p: Panel) = open(if (panel == p) null else p)

    fun open(p: Panel?) {
        // text being edited is kept as another panel opens (Colours stays beside it: the letters chosen take its colour)
        if (p != null && textEndsFor(p)) text.end(true)
        panel = p
        // what opens over a panel goes with it
        menu = null
        alert = null
        delaysOpen = false
        brushScalingOpen = false
    }

    /**
     * The canvas changed: what the interface reads from it is read again. The time-lapse keeps it
     * as a frame unless [lapse] is off (a stroke still under way: one frame for each stroke, once
     * it ends, as the phone records).
     */
    fun changed(lapse: Boolean = true) {
        revision++
        session?.let(::keepColour)
        // a stroke's colour went into the history as it ended
        history = colourHistory.colours().map { it.toInt() }
        // a colour picked while text is edited went to its letters chosen
        if (text.editing) text.reread()
        // drawing assist is the current layer's
        session?.let { s ->
            if (guideEditing || guide?.on == true) guide = s.guide()
            readAnimation(s)
        }
        // a stroke held still snapped to a shape, or the shape went (kept, undone)
        readShape(s = session)
        // the canvas as it now is, for the Reference window and the time-lapse
        reference.refresh()
        if (lapse) timeLapse.record { say("Time-lapse", it) }
    }

    /** Time-lapse Replay opens over everything. */
    fun openReplay() {
        open(null)
        replaying = true
    }

    /** Actions › Video › Time-lapse Recording. */
    fun setTimeLapseRecording(on: Boolean) = timeLapse.changeRecording(on)

    /** What Canvas information's Video page reads of the time-lapse. */
    fun lapseFacts(): LapseFacts? = timeLapse.facts()

    /** Animation Assist (or Page Assist: [AnimationSettings.pages]) as the core keeps it; null while both are off. */
    var animation by mutableStateOf<AnimationSettings?>(null)
        private set

    /** The frames' layers; each place along the strip, its frame; the current frame; the place playing. */
    var animationFrameIds by mutableStateOf<List<ULong>>(emptyList())
        private set
    var animationPlaces by mutableStateOf<List<Int>>(emptyList())
        private set
    var currentFrame by mutableStateOf<Int?>(null)
        private set
    var playingPlace by mutableStateOf<Int?>(null)
        private set

    /** Animation Assist's Settings, or the current frame's options, open over its bar. */
    var animationSettingsOpen by mutableStateOf(false)
    var frameOptionsOpen by mutableStateOf(false)

    /** The frames' pictures on the strip, by layer. */
    val frameThumbs = mutableStateMapOf<ULong, ImageBitmap>()

    private var thumbJob: Job? = null
    private var playJob: Job? = null
    private val playLock = Any()
    private var playRound = 0

    /** Actions › Canvas › Animation Assist and Page Assist (one at a time: the core turns the other off). */
    fun setAnimationAssist(on: Boolean) {
        stopPlaying()
        session?.setAnimationAssist(on)
        changed()
    }

    fun setPageAssist(on: Boolean) {
        stopPlaying()
        session?.setPageAssist(on)
        changed()
    }

    private fun readAnimation(s: CanvasSession) {
        val a = s.animationSettings()
        animation = a
        if (a == null) {
            if (animationFrameIds.isNotEmpty() || playingPlace != null) {
                stopPlaying()
                animationFrameIds = emptyList()
                animationPlaces = emptyList()
                currentFrame = null
                frameThumbs.clear()
            }
            animationSettingsOpen = false
            frameOptionsOpen = false
            return
        }
        val ids = s.animationFrames()
        animationFrameIds = ids
        animationPlaces = s.animationSequence().map { it.toInt() }
        currentFrame = s.currentFrame()?.toInt()
        // the pictures read again a moment after the last change, off the main thread
        thumbJob?.cancel()
        thumbJob = viewModelScope.launch {
            delay(THUMBS_AFTER_MS)
            for (id in ids) {
                val t = withContext(Dispatchers.Default) { runCatching { s.frameThumbnail(id, FRAME_THUMB_SIDE) }.getOrNull()?.toImageBitmap() }
                if (session !== s) return@launch
                if (t != null) frameThumbs[id] = t
            }
        }
    }

    /** A place on the strip tapped: its frame becomes the current one; the current one's options open (Animation Assist). */
    fun tapPlace(place: Int) {
        stopPlaying()
        val frame = animationPlaces.getOrNull(place) ?: return
        if (frame == currentFrame && animation?.pages == false) {
            frameOptionsOpen = !frameOptionsOpen
            animationSettingsOpen = false
            return
        }
        frameOptionsOpen = false
        animationFrameIds.getOrNull(frame)?.let { session?.selectLayer(it) }
        changed()
    }

    /** Add Frame (New Page): a frame after the current one. */
    fun addFrame() {
        stopPlaying()
        frameOptionsOpen = false
        session?.addFrame()
        changed()
    }

    private fun currentFrameId(): ULong? = currentFrame?.let { animationFrameIds.getOrNull(it) }

    fun duplicateFrame() {
        frameOptionsOpen = false
        currentFrameId()?.let { session?.duplicateLayer(it) }
        changed()
    }

    fun deleteFrame() {
        frameOptionsOpen = false
        currentFrameId()?.let { session?.deleteLayer(it) }
        changed()
    }

    /** Bumped as the hold changes, so its sheet reads it again. */
    var holdVersion by mutableIntStateOf(0)
        private set

    fun frameHold(): Int {
        holdVersion
        return currentFrameId()?.let { session?.frameHold(it)?.toInt() } ?: 0
    }

    /** The hold dragged to [frames]; [endFrameHold] makes the drag one undo step. */
    fun changeFrameHold(frames: Int) {
        val s = session ?: return
        val id = currentFrameId() ?: return
        s.changeFrameHold(id, frames.coerceIn(0, MAX_HOLD).toUInt(), false)
        animationPlaces = s.animationSequence().map { it.toInt() }
        holdVersion++
    }

    fun endFrameHold() {
        val s = session ?: return
        val id = currentFrameId() ?: return
        s.changeFrameHold(id, frameHold().toUInt(), true)
        changed()
    }

    /** A change on the Settings sheet (or the frame's options). */
    fun changeAnimation(f: (AnimationSettings) -> AnimationSettings) {
        val s = session ?: return
        val a = animation ?: return
        s.setAnimationSettings(f(a))
        animation = s.animationSettings()
    }

    fun togglePlaying() = if (playingPlace != null) stopPlaying() else play()

    /** Plays the frames in order, each on the beat at the frames per second set, as the playback says. */
    private fun play() {
        val s = session ?: return
        val a = animation ?: return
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
            var due = SystemClock.uptimeMillis().toDouble()
            while (true) {
                val place = order[at]
                playingPlace = place
                val frame = places[place]
                withContext(Dispatchers.Default) {
                    synchronized(playLock) { if (playRound == played) s.setPlayFrame(frame.toUInt()) }
                }
                val fps = (animation?.fps ?: a.fps).coerceAtLeast(1u)
                due = animationNextDue(due, SystemClock.uptimeMillis().toDouble(), fps)
                delay((due - SystemClock.uptimeMillis()).toLong().coerceAtLeast(0L))
                val next = animationNextStep(a.playback, order.size.toUInt(), at.toUInt(), step) ?: break
                at = next.at.toInt()
                step = next.step
            }
        }
    }

    fun stopPlaying() {
        playJob?.cancel()
        playJob = null
        if (playingPlace != null) {
            playingPlace = null
            synchronized(playLock) {
                playRound++
                session?.setPlayFrame(null)
            }
        }
    }

    /** The drawing guide as the core shows it (its lines and handles in window pixels). */
    var guide by mutableStateOf<GuideInfo?>(null)
        private set

    /** The Drawing Guide editor is open; its card pulled up; Type of Symmetry over it. */
    var guideEditing by mutableStateOf(false)
        private set
    var guideTall by mutableStateOf(false)
    var symmetryTypeOpen by mutableStateOf(false)

    /** Actions › Canvas › Drawing Guide. */
    fun setGuideOn(on: Boolean) {
        val s = session ?: return
        guide = s.setGuideOn(on)
        changed()
    }

    /** Edit Drawing Guide: the guide on, the canvas moving into the middle, the touches working its handles. */
    fun openGuideEditor() {
        val s = session ?: return
        open(null)
        if (!s.guide().on) s.setGuideOn(true)
        guide = s.guideEditBegin()
        s.setTouchGuideEditing(true)
        guideEditing = true
        guideTall = false
        symmetryTypeOpen = false
        followView()
    }

    /** The editor closes: Done keeps the changes, Cancel drops them (the guide stays on). */
    fun closeGuideEditor(keep: Boolean) {
        val s = session ?: return
        if (!guideEditing) return
        s.setTouchGuideEditing(false)
        guide = s.guideEditEnd(keep)
        guideNode = null
        guideKeypad = false
        guideEditing = false
        guideTall = false
        symmetryTypeOpen = false
        followView()
        changed()
    }

    fun chooseGuideKind(kind: GuideType) = changeGuide { it.setGuideKind(kind) }

    /** A change on the editor's card: the guide as it now is. */
    fun changeGuide(change: (CanvasSession) -> GuideInfo) {
        val s = session ?: return
        guide = change(s)
    }

    /** The guide's handles were dragged on the canvas, or a tap gave it a point (a handle's popover closes). */
    fun guideTouched() {
        session?.let { guide = it.guide() }
        guideNode = null
    }

    /** The popover over a tapped guide handle, if one is open: Reset, or a point's Delete and Select. */
    var guideNode by mutableStateOf<GuideNode?>(null)

    fun guideNodeTapped(point: Int?, x: Float, y: Float) {
        session?.let { guide = it.guide() }
        guideNode = GuideNode(point, x, y)
    }

    /** The grid size's keypad is up; its pill still "selected" (the first key replaces the value); something typed since it opened. */
    var guideKeypad by mutableStateOf(false)
        private set
    var guideKeypadFresh by mutableStateOf(true)
        private set
    private var guideTyped = ""
    private var guideTypedAny = false

    fun openGuideKeypad() {
        guideKeypad = true
        guideKeypadFresh = true
        guideTyped = ""
        guideTypedAny = false
    }

    /** A keypad key: a digit, Backspace (null), a unit, or Done. */
    fun guideKey(key: GuideKey) {
        val g = guide ?: return
        when (key) {
            is GuideKey.Digit -> {
                guideTyped = if (guideKeypadFresh) "${key.d}" else (guideTyped + key.d).take(6)
                guideKeypadFresh = false
                guideTypedAny = true
                changeGuide { it.setGuideLength(guideTyped, g.unit) }
            }
            GuideKey.Back -> {
                guideTyped = if (guideKeypadFresh) "" else guideTyped.dropLast(1)
                guideKeypadFresh = false
                changeGuide { it.setGuideLength(guideTyped, g.unit) }
            }
            is GuideKey.Measure -> {
                guideTyped = ""
                guideKeypadFresh = true
                changeGuide { it.setGuideLength("", key.unit) }
            }
            GuideKey.Done -> {
                // nothing typed: the grid goes to its smallest
                if (!guideTypedAny) changeGuide { it.setGuideSizeSlider(0f) }
                guideKeypad = false
            }
        }
    }

    /** The view moved (a gesture, the window): what is drawn over the canvas follows it. */
    fun refreshView() {
        val s = session ?: return
        // text being edited is drawn over the canvas where it now shows
        viewTick++
        if (guideEditing || guide?.on == true) guide = s.guide()
        if (crop != null) readCrop()
        if (transformBox != null) transformView = s.viewMatrix()
    }

    private var settling: Job? = null

    /** What is drawn over the canvas follows the view each frame while it moves into place. */
    fun followView() {
        val s = session ?: return
        settling?.cancel()
        settling = viewModelScope.launch {
            val until = System.nanoTime() + (s.viewSettleSeconds() * 1e9).toLong() + SETTLE_MARGIN_NS
            while (System.nanoTime() < until && s.viewMoving()) {
                refreshView()
                delay(FRAME_MS)
            }
            refreshView()
        }
    }

    /** The tool the canvas paints with, as the core keeps it. */
    fun tool(): ToolKind = session?.info()?.tool ?: ToolKind.PAINT

    /** A tool's button: the tool chosen, or the brush library when it already was. */
    fun tapTool(t: ToolKind) {
        val s = session ?: return
        if (s.info().tool == t && panel == null) {
            panel = Panel.Brushes
        } else {
            s.setTool(t)
            panel = null
        }
        changed()
    }

    /** The shape a stroke held still snapped to, while it is open; its nodes shown (the bar's Edit). */
    var quickShape by mutableStateOf<io.github.artcraftandroid.procraft.core.QuickShapeInfo?>(null)
        private set
    var shapeEditing by mutableStateOf(false)

    private fun readShape(s: CanvasSession?) {
        quickShape = s?.quickshapeInfo()
        if (quickShape == null) shapeEditing = false
    }

    /** The snapped shape re-formed as [kind] (the bar's kinds). */
    fun chooseShape(kind: io.github.artcraftandroid.procraft.core.QuickShapeKind) {
        quickShape = session?.quickshapeChoose(kind) ?: quickShape
    }

    /** The snapped shape kept as drawn (the bar's Done). */
    fun shapeDone() {
        session?.quickshapeDone()
        readShape(session)
        changed()
    }

    /** The side bar's sliders as the core holds them for the tool's brush: size, then Pressure. */
    fun sliders(): Pair<Float, Float> = session?.let { s -> s.info().size to sliderOfPressure(s.brushPressure()) } ?: (0.3f to 1f)

    /** The brush's tip across on the screen at its size, for the side bar's card. */
    fun tipOnScreen(): androidx.compose.ui.unit.Dp {
        val info = session?.info() ?: return 0.dp
        val density = getApplication<Application>().resources.displayMetrics.density
        return (info.brushDiameter * info.zoom / density).dp
    }

    fun setSize(v: Float) {
        session?.setBrushSize(v)
        changed()
    }

    /** The Pressure slider at [v] (0 to 1): the finger paints at 1% to 100%. */
    fun setPressure(v: Float) {
        session?.setBrushPressure(pressureOfSlider(v))
        changed()
    }

    /** Every stroke's smoothing, as Actions › Prefs sets it. */
    var stabilisation by mutableFloatStateOf(prefs.stabilisation)
        private set
    var motionFiltering by mutableFloatStateOf(prefs.motionFiltering)
        private set
    var motionExpression by mutableFloatStateOf(prefs.motionExpression)
        private set
    var tipAttached by mutableStateOf(prefs.tipAttached)
        private set

    /** Changes the strokes' smoothing, kept for next time and handed to the canvas. */
    fun changeInput(stabilisation: Float = this.stabilisation, motion: Float = motionFiltering, expression: Float = motionExpression, tip: Boolean = tipAttached) {
        this.stabilisation = stabilisation.coerceIn(0f, 1f)
        motionFiltering = motion.coerceIn(0f, 1f)
        motionExpression = expression.coerceIn(0f, 1f)
        tipAttached = tip
        prefs.stabilisation = this.stabilisation
        prefs.motionFiltering = motionFiltering
        prefs.motionExpression = motionExpression
        prefs.tipAttached = tip
        session?.let { applyInput(it) }
    }

    private fun applyInput(s: CanvasSession) = s.setInputSettings(stabilisation, motionFiltering, motionExpression, 0f, tipAttached, emptyList())

    /** Delays & Timers as set, its sheet open, Brush scaling and its menu open. */
    var delays by mutableStateOf(prefs.delays)
        private set
    var delaysOpen by mutableStateOf(false)
    var brushOnScreen by mutableStateOf(prefs.brushOnScreen)
        private set
    var brushScalingOpen by mutableStateOf(false)

    fun changeDelay(row: DelayRow, value: Float) {
        delays = delays.with(row, value)
        prefs.delays = delays
        session?.let { applyTouches(it) }
    }

    fun changeBrushScaling(onScreen: Boolean) {
        brushOnScreen = onScreen
        prefs.brushOnScreen = onScreen
        session?.setBrushScaling(onScreen)
    }

    private fun applyTouches(s: CanvasSession) {
        s.setTouchSettings(pocketTouchSettings(delays, quickShapeHold))
        s.setSelectionVisibility(delays.maskVisibility)
    }

    /** Canvas information (Actions › Canvas) is open over everything. */
    var canvasInfoOpen by mutableStateOf(false)

    fun openCanvasInfo() {
        open(null)
        canvasInfoOpen = true
    }

    /**
     * Canvas information's Done: the artwork's [name] (unless blank) and [author]; the author's
     * [photo] (a picture's bytes, if one was picked) and [signature] (strokes of x, y across its
     * box) kept in the artwork's folder off the main thread; and the colour profile [profile], if
     * another was picked (the colour in use turned into it).
     */
    fun keepCanvasInfo(name: String, author: String, photo: ByteArray?, signature: List<List<Float>>, profile: String?) {
        val s = session ?: return
        if (name.isNotBlank() && name.trim() != s.name()) s.setName(name.trim())
        s.setAuthor(author)
        if (profile != null) {
            val from = s.profile()
            val rgb = s.color().let { c -> c.take(3).fold(0) { acc, v -> (acc shl 8) or (v.coerceIn(0f, 1f) * 255f + 0.5f).toInt() } }
            if (s.changeProfile(profile)) {
                val to = convertColor(rgb.toUInt(), from, profile).toInt()
                s.setColor(((to shr 16) and 0xFF) / 255f, ((to shr 8) and 0xFF) / 255f, (to and 0xFF) / 255f)
            }
        }
        val dir = (screen as? PocketScreen.Canvas)?.dir
        if (dir != null) {
            viewModelScope.launch(Dispatchers.IO) {
                if (photo != null) runCatching { io.github.artcraftandroid.procraft.core.writePhoto(dir, photo) }.onFailure { Log.e(TAG, "keeping the photo", it) }
                runCatching { io.github.artcraftandroid.procraft.core.writeSignature(dir, signature) }.onFailure { Log.e(TAG, "keeping the signature", it) }
            }
        }
        changed()
    }

    /** The cluster and the side bar have stepped aside while painting (Auto-hide Interface). */
    var barsHidden by mutableStateOf(false)
        private set

    /** Where the cluster and the side bar stand now, window pixels: what may step aside. */
    var barEdges: List<Edges> = emptyList()

    private var lastLaid = 0L
    private var barsBack: Job? = null

    /**
     * After each touch: Auto-hide Interface (while a stroke is laid the cluster and the side bar
     * step aside if they cover any of the canvas, and come back once none has been laid for its
     * delay in Delays & Timers; the shared core decides), and Crop & Resize's frame read again.
     */
    fun followTouch() {
        val s = session ?: return
        viewTick++
        if (crop != null) readCrop()
        val painting = s.layingStroke()
        val now = System.nanoTime()
        if (painting) lastLaid = now
        val wait = delays.autoHide.toDouble()
        val cover = painting && !barsHidden && s.info().let { i -> barsCover(canvasEdges(s.viewMatrix(), i.width.toInt(), i.height.toInt()), barEdges) }
        when (autoBarsStep(true, painting, !barsHidden, barsHidden, cover, (now - lastLaid) / 1e9, wait)) {
            BarsStep.HIDE -> barsHidden = true
            BarsStep.SHOW -> barsHidden = false
            BarsStep.STAY -> Unit
        }
        // let go: looked at again once the delay has gone
        barsBack?.cancel()
        if (barsHidden && !painting) {
            barsBack = viewModelScope.launch {
                delay((wait * 1000).toLong().coerceAtLeast(0L) + 1L)
                followTouch()
            }
        }
    }

    /** Crop & Resize, while it is open, as the core shows it; its card pulled up. */
    var crop by mutableStateOf<CropShown?>(null)
        private set
    var cropTall by mutableStateOf(false)

    /** Crop & Resize starts: the canvas fitted and shrunk, the whole of it in the frame, the touches working the frame. */
    fun beginCrop() {
        val s = session ?: return
        open(null)
        s.cropBegin()
        s.setTouchCropping(true)
        cropTall = false
        readCrop()
        followView()
    }

    fun readCrop() {
        crop = session?.cropShown()
    }

    /** A change on Crop & Resize's card, then the crop read again. */
    fun changeCrop(change: (CanvasSession) -> Unit) {
        session?.let(change)
        readCrop()
    }

    /** Crop & Resize ends: Done crops (and resizes) the canvas, Cancel leaves it; either way it is fitted again. */
    fun endCrop(keep: Boolean) {
        val s = session ?: return
        if (crop == null) return
        crop = null
        cropTall = false
        s.setTouchCropping(false)
        s.cropEnd(keep)
        // a crop the graphics couldn't make: the canvas is as it was, and says so
        s.takeFailure()?.let(::tell)
        followView()
        changed()
    }

    /**
     * Transform, while its sheet is open: the box as the core last gave it, the view it is drawn
     * through (`[a, b, c, d, e, f]`, window pixels) and the kind chosen; the node a touch holds and
     * where, and the rotate or box-turning node let go away from its place (it springs back).
     */
    var transformBox by mutableStateOf<TransformBox?>(null)
        private set
    var transformView by mutableStateOf<List<Float>>(emptyList())
        private set
    var transformKind by mutableStateOf(TransformKind.FREEFORM)
        private set
    var transformHeld by mutableStateOf<Pair<TransformHandle, Offset>?>(null)
        private set
    var transformLetGo by mutableStateOf<Pair<TransformHandle, Offset>?>(null)

    /** Warp's Advanced Mesh (kept between runs): all 16 of the warp's points shown and taken by a touch, tethered along the rows. */
    var advancedMesh by mutableStateOf(prefs.advancedMesh)
        private set

    fun toggleAdvancedMesh() {
        advancedMesh = !advancedMesh
        prefs.advancedMesh = advancedMesh
    }

    /** Transform's Snapping page (kept between runs): Magnetics, Snapping, its distance and velocity. */
    var transformGuides by mutableStateOf(GuideSettings(prefs.magnetics, prefs.snapping, prefs.snapDistance, prefs.snapVelocity))
        private set

    fun changeTransformGuides(g: GuideSettings) {
        transformGuides = g
        prefs.magnetics = g.magnetics
        prefs.snapping = g.snapping
        prefs.snapDistance = g.distance
        prefs.snapVelocity = g.velocity
        session?.transformSetGuides(g)
    }

    /** Transform's interpolation (kept between runs): Bilinear at first. */
    var transformInterpolation by mutableStateOf(Interpolation.entries.getOrElse(prefs.interpolation) { Interpolation.BILINEAR })
        private set

    fun chooseInterpolation(i: Interpolation) {
        transformInterpolation = i
        prefs.interpolation = i.ordinal
        session?.transformSetInterpolation(i)
    }

    /** The box the core gave after a change (begun, a kind chosen, a button, a drag); none keeps the one shown. Only while Transform is open. */
    fun showTransform(box: TransformBox?, kind: TransformKind = transformKind) {
        val s = session ?: return
        if (panel != Panel.Transform) return
        transformKind = kind
        if (box != null) transformBox = box
        transformView = s.viewMatrix()
    }

    /** A transform's touch holds [handle] at window pixel ([x], [y]); none: nothing held (the pointer went). */
    fun holdTransform(handle: TransformHandle?, x: Float, y: Float) {
        if (transformBox == null) return
        transformHeld = handle?.let { it to Offset(x, y) }
    }

    /** A transform's touch let go of [handle] at window pixel ([x], [y]): a rotate or box-turning node springs back from there. */
    fun letGoTransform(handle: TransformHandle, x: Float, y: Float) {
        transformHeld = null
        if (transformBox != null && (handle == TransformHandle.Rotate || handle == TransformHandle.TurnBox)) transformLetGo = handle to Offset(x, y)
    }

    /** Transform's sheet closed: the box goes. */
    fun clearTransform() {
        transformBox = null
        transformHeld = null
        transformLetGo = null
    }

    /**
     * Actions › Add › Insert a file, Insert a photo, Take a photo: the picture at [uri] on a new
     * layer above the current one, fitted to the canvas, then Transform open on it; a video's or a
     * moving GIF's frames go on the timeline instead. Told on the message bar when it can't be.
     */
    fun insertPicture(uri: android.net.Uri) {
        val s = session ?: return
        val context: Application = getApplication()
        open(null)
        viewModelScope.launch {
            val type = withContext(Dispatchers.IO) { runCatching { context.contentResolver.getType(uri) }.getOrNull() }
            val name = withContext(Dispatchers.IO) { providedName(context, uri) }
            if (isVideo(type, name)) {
                insertVideoFrames(s, uri)
                return@launch
            }
            if (isGif(type, name)) {
                val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
                // a still GIF is none: it comes in as a picture
                val frames = bytes?.takeIf { session === s }?.let { withContext(Dispatchers.Default) { runCatching { s.insertGifFrames(it, false) }.getOrNull() } }
                if (frames != null) {
                    changed()
                    if (frames.added == 0u) say("Insert", if (frames.full) "no room for more layers" else "this picture can't be opened")
                    else say("Frames", "saved to timeline")
                    return@launch
                }
            }
            val image = withContext(Dispatchers.IO) { readPicture(context, uri, premultiplied = false, most = INSERT_MOST_SIDE) }
            if (session !== s) return@launch
            when {
                image == null -> say("Insert", "this picture can't be opened")
                s.insertImage(image, false) == null -> say("Insert", "no room for more layers")
                else -> {
                    changed()
                    open(Panel.Transform)
                }
            }
        }
    }

    /**
     * A video's frames as layers above the current one, each fitted to the canvas, at the
     * animation's frame rate ([VIDEO_FPS] with none), for as many as there is room; Animation
     * Assist comes on with them in its timeline, as the tablet brings them.
     */
    private suspend fun insertVideoFrames(s: CanvasSession, uri: android.net.Uri) {
        val context: Application = getApplication()
        val fps = animation?.fps?.toInt() ?: VIDEO_FPS
        var added = 0
        var full = false
        withContext(Dispatchers.IO) {
            val retriever = android.media.MediaMetadataRetriever()
            try {
                retriever.setDataSource(context, uri)
                val ms = retriever.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L
                for (us in videoFrameTimes(ms, fps)) {
                    if (session !== s) break
                    val frame = retriever.getFrameAtTime(us, android.media.MediaMetadataRetriever.OPTION_CLOSEST) ?: continue
                    val image = try {
                        frameImage(frame)
                    } finally {
                        frame.recycle()
                    }
                    if (s.insertFrame(image, false) == null) {
                        full = true
                        break
                    }
                    added++
                }
            } catch (e: Exception) {
                Log.w("Pocket", "a video's frames", e)
            } finally {
                runCatching { retriever.release() }
            }
        }
        if (session !== s) return
        when {
            added == 0 -> say("Insert", if (full) "no room for more layers" else "this video can't be opened")
            else -> {
                if (animation.let { it == null || it.pages }) setAnimationAssist(true) else changed()
                say("Frames", "saved to timeline")
            }
        }
    }

    /**
     * Actions › Add › Add text: "Text" on a new text layer above the current one, in a medium sans
     * in the colour in use, sized and placed as new text is (the core lays it out once it has the
     * phone's fonts).
     */
    fun addText() {
        val s = session ?: return
        open(null)
        val window = getApplication<Application>().resources.displayMetrics
        viewModelScope.launch {
            val style = withContext(Dispatchers.IO) {
                addTextFontsOnce(getApplication())
                mediumStyle(textStyleFaces().map { Triple(it.name, it.weight.toInt(), it.italic) })
            }
            if (session !== s) return@launch
            val (w, h) = window.widthPixels.toFloat() to window.heightPixels.toFloat()
            // the phone zooms the canvas out, its middle in the window's, and keeps it so after the edit
            val going = s.settleToFitShare(TEXT_ZOOM_SHARE)
            followView()
            // sized for the view it settles to (the core takes that one)
            val placed = s.newTextPlaced(newTextInfo(s.color(), style), w, h, window.density * NEW_TEXT_SCALE)
            // its middle just above the canvas's top (the core keeps new text on the canvas, the phone doesn't)
            val info = textBox(placed).getOrNull(3)?.let { tall -> newTextAbove(going, window.density, tall) }?.let { placed.copy(y = it) } ?: placed
            if (s.textBegin(null, info) == null) {
                say("Add text", "no room for more layers")
                return@launch
            }
            // edited at once: all of it chosen, the keyboard up
            text.begin(s, info)
            changed()
        }
    }

    /** A text layer's Edit Text: its words edited again, all of them chosen. */
    fun editText(l: io.github.artcraftandroid.procraft.core.LayerInfo) {
        val s = session ?: return
        open(null)
        viewModelScope.launch {
            withContext(Dispatchers.IO) { addTextFontsOnce(getApplication()) }
            if (session !== s) return@launch
            val info = s.layerText(l.id) ?: return@launch
            s.textBegin(l.id, info) ?: return@launch
            text.begin(s, info)
            changed()
        }
    }

    /**
     * Paint (or Smudge or Erase) touched the text layer in use: the alert offers to rasterize it, to
     * paint on it ([then], once it is), or to edit its words instead.
     */
    fun askRasterize(then: () -> Unit = {}) {
        val s = session ?: return
        if (alert != null) return
        val l = s.layers().firstOrNull { it.current } ?: return
        alert = rasterizeAlert(
            rasterize = {
                s.rasterizeLayer(l.id)
                changed()
                then()
            },
            edit = { editText(l) },
        )
    }

    /** An adjustment chosen on the text layer in use: made a picture at once, nothing asked (its name kept). */
    fun rasterizeInUse() {
        val s = session ?: return
        val l = s.layers().firstOrNull { it.current } ?: return
        if (s.rasterizeLayer(l.id)) changed()
    }

    /** The layer in use is a text layer (its words still editable). */
    fun textLayerInUse(): Boolean {
        val s = session ?: return false
        val l = s.layers().firstOrNull { it.current } ?: return false
        return s.layerText(l.id) != null
    }

    /** Selection's Feather page: how much the selection's edges are softened (0..1, none at first). */
    var featherAmount by mutableFloatStateOf(0f)
        private set
    private val featherLock = kotlinx.coroutines.sync.Mutex()
    private var featherWanted: Float? = null

    /**
     * Feathers the selection by [amount] from how it was when the page opened. A big selection takes
     * a while: off the main thread, one at a time, the newest amount when it gets there.
     */
    fun featherTo(amount: Float) {
        featherAmount = amount
        val s = session ?: return
        val idle = featherWanted == null
        featherWanted = amount
        if (!idle) return
        viewModelScope.launch {
            featherLock.withLock {
                while (true) {
                    val a = featherWanted ?: break
                    withContext(Dispatchers.Default) { runCatching { s.selectFeather(a) } }
                    if (featherWanted == a) {
                        featherWanted = null
                        break
                    }
                }
            }
            changed()
        }
    }

    /** Feather's page opened: from none. */
    fun featherBegin() {
        featherAmount = 0f
    }

    /** Feather's page closed: its feathering one undo step, the line where it fades out gone. */
    fun featherDone() {
        val s = session ?: return
        viewModelScope.launch {
            featherLock.withLock { withContext(Dispatchers.Default) { runCatching { s.selectFeatherLetGo(); s.selectFeatherDone() } } }
            changed()
        }
    }

    /** Selection's Save & Load page: the kept selections' pictures (white where they select), oldest first. */
    var savedSelections by mutableStateOf<List<ImageBitmap?>>(emptyList())
        private set

    fun refreshSavedSelections() {
        val s = session ?: return
        savedSelections = (0 until s.savedSelectionCount().toInt()).map { i ->
            runCatching { s.savedSelectionThumbnail(i.toUInt(), SAVED_SELECTION_WIDE, SAVED_SELECTION_TALL)?.toImageBitmap() }.getOrNull()
        }
    }

    /** Keeps the selection to load again (the page's Add). */
    fun saveSelection() {
        session?.saveSelection() ?: return
        refreshSavedSelections()
    }

    /** Makes kept selection [i] the selection again. */
    fun loadSelection(i: Int) {
        session?.loadSelection(i.toUInt()) ?: return
        changed()
    }

    /** The Copy & Paste panel (three fingers swiped down) is open. */
    var copyPasteOpen by mutableStateOf(false)

    /** What was cut or copied, to paste; none yet. */
    var clipboard by mutableStateOf<ThumbnailImage?>(null)
        private set

    /** The eyedropper under a held finger: where, and the colour under it once read. */
    var picking by mutableStateOf<PickRing?>(null)
        private set

    private var pickJob: Job? = null
    private var pendingPick: Pair<Float, Float>? = null

    /** Cut: the current layer's content (within the selection) to the clipboard, cleared from the layer. */
    fun cut() = clip { it.cutLayer() }

    /** Copy: the current layer's content (within the selection) to the clipboard. */
    fun copy() = clip { it.copyLayer() }

    /** Copy All: the whole canvas as it shows, to the clipboard. */
    fun copyAll() = clip { it.copyCanvas() }

    /** Paste: the clipboard on a new layer. */
    fun paste() {
        val s = session ?: return
        val image = clipboard ?: return
        s.paste(image)
        closeCopyPaste()
    }

    /** Duplicate: the selection on a layer of its own, or without one the current layer copied. */
    fun duplicate() {
        val s = session ?: return
        if (s.hasSelection()) s.copySelectionToLayer() else s.layers().firstOrNull { it.current }?.let { s.duplicateLayer(it.id) }
        closeCopyPaste()
    }

    /** Cut & Paste: the selection moved onto a layer of its own. */
    fun cutAndPaste() {
        val s = session ?: return
        val cut = s.cutLayer() ?: return closeCopyPaste()
        s.pasteFromSelection(cut)
        closeCopyPaste()
    }

    private fun clip(take: (CanvasSession) -> ThumbnailImage?) {
        val s = session ?: return
        take(s)?.let { clipboard = it }
        closeCopyPaste()
    }

    private fun closeCopyPaste() {
        copyPasteOpen = false
        panel = null
        changed()
    }

    /**
     * The held finger's eyedropper moved to window pixel ([x], [y]): the colour under it is read
     * off the main thread, the newest point replacing any not read yet.
     */
    fun pickAt(x: Float, y: Float) {
        pendingPick = x to y
        picking = PickRing(x, y, picking?.rgb)
        if (pickJob?.isActive == true) return
        pickJob = viewModelScope.launch {
            while (true) {
                val (px, py) = pendingPick ?: break
                pendingPick = null
                val s = session ?: break
                val rgb = withContext(Dispatchers.Default) { runCatching { s.pick(px, py, 1u)?.rgb?.toInt() }.getOrNull() }
                val now = picking ?: break
                picking = PickRing(px, py, rgb ?: now.rgb)
            }
        }
    }

    /** The eyedropper over the Reference window's picture at window pixel ([x], [y]): the colour there, [rgb]. */
    fun showPick(x: Float, y: Float, rgb: Int) {
        picking = PickRing(x, y, rgb)
    }

    /** The finger let go: the colour under it becomes the one in use (once read, for a quick lift). */
    fun finishPick() {
        val job = pickJob
        viewModelScope.launch {
            job?.join()
            picking?.rgb?.let { rgb -> session?.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f) }
            picking = null
            pendingPick = null
            changed()
        }
    }

    fun cancelPick() {
        pendingPick = null
        picking = null
    }

    fun undo() {
        val s = session ?: return
        if (text.editing) {
            // a change to the box's width goes back a step at a time; otherwise the edit is kept and
            // undone as a step (a text an undo took back to editing: its own step undone)
            if (!text.stepBox(undo = true)) text.undo { if (session === s) step(s.undo(), "Undo") }
            return
        }
        // a finished text's step takes it back to editing that text first
        s.textUndoLayer()?.let { id ->
            s.layerText(id)?.let { info ->
                if (s.textBegin(id, info) != null) {
                    text.begin(s, info, keyboard = false)
                    changed()
                    return
                }
            }
        }
        step(s.undo(), "Undo")
    }

    fun redo() {
        if (text.editing) {
            if (!text.stepBox(undo = false)) text.end(true)
            return
        }
        step(session?.redo(), "Redo")
    }

    /** An undo or redo the touches or a button did: its message, as the phone shows it. */
    fun step(name: String?, verb: String) {
        changed()
        if (name == null) return
        message = verb to name
        messageJob?.cancel()
        messageJob = viewModelScope.launch {
            delay(MESSAGE_MS)
            message = null
        }
    }

    /** The message bar shows [bold] then [rest] for a moment. */
    fun say(bold: String, rest: String) {
        message = bold to rest
        messageJob?.cancel()
        messageJob = viewModelScope.launch {
            delay(MESSAGE_MS)
            message = null
        }
    }

    /** Makes a new artwork the size of a [screenWidth] × [screenHeight] pixel screen and opens it. */
    fun newCanvas(screenWidth: Int, screenHeight: Int) = start {
        val (w, h) = screenCanvas(screenWidth, screenHeight)
        val dir = newFolder()
        CanvasSession(w.toUInt(), h.toUInt()) to dir
    }

    /** Makes a new artwork as [preset] says (size, resolution, colour profile) and opens it. */
    fun newCanvas(preset: CanvasPreset) = start {
        val dir = newFolder()
        val s = CanvasSession(presetWidth(preset), presetHeight(preset))
        s.setNewProfile(preset.profile)
        s.setDpi(preset.dpi)
        s to dir
    }

    fun open(item: GalleryItem) = start {
        CanvasSession.open(item.dir) to item.dir
    }

    /** Photo: a picture from the phone's photos made a new artwork, and opened. */
    fun importPhoto(uri: android.net.Uri) = start {
        val image = readPicture(getApplication<Application>(), uri) ?: error("the picture can't be read")
        CanvasSession.fromImage(image, "Untitled Artwork") to newFolder()
    }

    /**
     * Import, and files opened with the app: each brought in as what it is. Artworks (our packages,
     * the other app's, layered PSDs, pictures) are made new artworks at the gallery's start; a
     * palette joins the palettes; brushes wait in the app's folder for them (both interfaces') and
     * join the library as a canvas opens, at once if one is open; a plugin is told to be added in
     * the full interface (this one has no plugins yet). [said] hears how many couldn't be.
     */
    fun importFiles(uris: List<android.net.Uri>, said: (Int) -> Unit) {
        val context: Application = getApplication()
        viewModelScope.launch {
            val came = withContext(Dispatchers.IO) { uris.map { uri -> uri to bringIn(context, uri) } }
            items = withContext(Dispatchers.IO) { listed() }
            for ((uri, kind) in came) if (kind == FileKind.Palette) palettes.importFile(uri)
            if (came.any { it.second == FileKind.Plugin }) tell(PLUGIN_ELSEWHERE)
            if (came.any { it.second == FileKind.Brushes }) {
                if (session != null) addPendingBrushes() else tell("Brushes will be added to the library when a canvas opens.")
            }
            val failed = came.count { it.second == null }
            if (failed > 0) said(failed)
        }
    }

    /**
     * The file at [uri] brought in as what it is (see [importFiles]), off the main thread: what it
     * was taken as, a palette to read yet; none if it couldn't be.
     */
    private fun bringIn(context: Application, uri: android.net.Uri): FileKind? {
        val name = providedName(context, uri)
        val head = readHead(context, uri)
        when (val kind = fileKind(name, head)) {
            FileKind.Plugin, FileKind.Palette -> return kind
            FileKind.Brushes -> return copyIn(context, uri)?.let { f -> keepBrushFile(f, name) }
            FileKind.Artwork -> {}
        }
        // a zip is told by what it holds: brushes or swatches named otherwise, else an artwork
        val zip = if (isZip(head)) copyIn(context, uri) ?: return null else null
        try {
            when (zip?.let { f -> runCatching { io.github.artcraftandroid.procraft.core.zipFileKind(f.path) }.getOrNull() }) {
                io.github.artcraftandroid.procraft.core.ZipKind.Brushes -> return zip?.let { f -> keepBrushFile(f, name) }
                io.github.artcraftandroid.procraft.core.ZipKind.Swatches -> return FileKind.Palette
                else -> {}
            }
            val dir = newFolder()
            val title = name?.substringBeforeLast('.')?.trim()?.ifBlank { null } ?: "Untitled Artwork"
            val ok = when (importKind(name, context.contentResolver.getType(uri), head)) {
                ImportKind.Psd -> copyIn(context, uri)?.let { f -> try { importPsdFile(f, dir, title) } finally { f.delete() } } ?: false
                ImportKind.Picture -> readPicture(context, uri)?.let { image ->
                    runCatching {
                        CanvasSession.fromImage(image, title).use {
                            it.prepareOffscreen()
                            it.save(dir)
                        }
                    }.isSuccess
                } ?: false
                ImportKind.Package -> (zip ?: copyIn(context, uri))?.let { f -> try { importPackage(f, dir) } finally { if (f !== zip) f.delete() } } ?: false
            }
            if (!ok) runCatching { store.delete(dir) }
            return if (ok) FileKind.Artwork else null
        } finally {
            zip?.delete()
        }
    }

    /** The copy [f] of a brush file called [name] put to wait for a canvas: brushes, or none if it couldn't be (the copy let go). */
    private fun keepBrushFile(f: File, name: String?): FileKind? {
        val kept = runCatching { keepPendingBrushFile(pendingBrushDir, f, name ?: "Imported.brush") }.getOrDefault(false)
        if (f.exists()) f.delete()
        return if (kept) FileKind.Brushes else null
    }

    /** Where brush files wait for a canvas to open: the app's folder for them, both interfaces'. */
    private val pendingBrushDir get() = File(getApplication<Application>().filesDir, PENDING_BRUSH_FOLDER)

    /** The reading of the brush files waiting for a canvas, while it goes on. */
    private var pendingBrushesReading: Job? = null

    /**
     * Brush files waiting for a canvas (brought in while none was open, here or in the full
     * interface) join the open canvas's library, each once read, off the main thread; the library
     * then kept. A file stays for the next canvas if this one closes first; one that closed the
     * app as it was read is let go, not read again at every canvas opened.
     */
    private fun addPendingBrushes() {
        if (pendingBrushesReading?.isActive == true) return
        pendingBrushesReading = viewModelScope.launch {
            val dir = pendingBrushDir
            var unread = withContext(Dispatchers.IO) { dropUnreadPendingBrushFiles(dir) } > 0
            var added: CanvasSession? = null
            while (true) {
                val s = session ?: break
                val (f, name) = withContext(Dispatchers.IO) { takePendingBrushFile(dir) } ?: break
                var done = false
                try {
                    // named after the set (for another app's file); a big set read a brush at a time
                    val read = withContext(Dispatchers.Default) {
                        runCatching { io.github.artcraftandroid.procraft.core.readBrushesFile(f.path, name.substringAfter('-'), null) }
                            .onFailure { Log.e(TAG, "reading a brush file", it) }.getOrNull()
                    }
                    if (session !== s) {
                        read?.destroy()
                        break
                    }
                    if (read != null) {
                        val joined = withContext(Dispatchers.IO) { runCatching { s.addBrushesRead(read, 0u) != null }.getOrDefault(false) }
                        read.destroy()
                        if (joined) added = s else unread = true
                    } else {
                        unread = true
                    }
                    done = true
                    withContext(Dispatchers.IO) { f.delete() }
                } finally {
                    // the canvas closed first: the file waits for the next
                    if (!done) withContext(kotlinx.coroutines.NonCancellable + Dispatchers.IO) { putBackPendingBrushFile(f, name) }
                }
            }
            added?.let { s ->
                withContext(Dispatchers.IO) { runCatching { s.keepBrushes(brushesDir) }.onFailure { Log.e(TAG, "keeping the brushes", it) } }
                if (session === s) changed()
            }
            if (unread) tell("A brush file couldn't be read.") else if (added != null) tell("Brushes added to the library.")
        }
    }

    /** Opens the artwork changed last (the home screen's Recent artwork); nothing if there is none or one is open. */
    fun openMostRecent() {
        if (busy || session != null) return
        viewModelScope.launch {
            val dir = withContext(Dispatchers.IO) { runCatching { store.mostRecent()?.dir }.getOrNull() } ?: return@launch
            openFolder(dir)
        }
    }

    /** Share: the artworks [dirs] written as [format], handed to the app the user picks; [said] hears when none could be. */
    fun shareArtworks(context: android.content.Context, dirs: Collection<String>, format: String, said: () -> Unit) {
        val names = items.associate { it.dir to it.name }
        viewModelScope.launch {
            val files = withContext(Dispatchers.IO) {
                val folder = freshShareFolder(context, "artworks")
                val taken = mutableSetOf<String>()
                dirs.mapNotNull { dir ->
                    val name = freeName(sharedArtworkName(names[dir].orEmpty()), shareExtension(format), taken).also { taken += it }
                    File(folder, name).takeIf { writeArtwork(dir, format, it) }
                }
            }
            if (files.isEmpty()) said() else shareFiles(context, files)
        }
    }

    /** The Deleting card while the gallery's artworks go: the one going and how far it has come (0..1). */
    var deleting by mutableStateOf<Deleting?>(null)
        private set

    /**
     * The gallery's artworks [dirs] go (after the delete dialog), the Deleting card showing meanwhile
     * (at least [Deleting.SHOWN_MS]); or they are duplicated, or stacked together.
     */
    fun deleteArtworks(dirs: Collection<String>) {
        if (dirs.isEmpty()) return
        val names = items.associate { it.dir to it.name }
        val all = dirs.toList()
        viewModelScope.launch {
            val started = System.currentTimeMillis()
            deleting = Deleting(names[all.first()].orEmpty(), 0f)
            items = withContext(Dispatchers.IO) {
                all.forEachIndexed { i, dir ->
                    deleting = Deleting(names[dir].orEmpty(), i.toFloat() / all.size)
                    runCatching { store.delete(dir) }.onFailure { Log.e(TAG, "deleting an artwork", it) }
                }
                deleting = deleting?.copy(done = 1f)
                listed()
            }
            delay((Deleting.SHOWN_MS - (System.currentTimeMillis() - started)).coerceAtLeast(0L))
            deleting = null
        }
    }

    fun duplicateArtworks(dirs: Collection<String>) = gallery { dirs.forEach { store.duplicate(it) } }

    fun stackArtworks(dirs: Collection<String>) = gallery { if (dirs.size > 1) store.stackPicked(dirs.toList()) }

    /** The artwork in [dir] dropped onto [onto]: an artwork makes a stack with it there (this one on top), a stack takes it in on top. */
    fun dropOnto(dir: String, onto: String) = gallery { if (dir != onto) store.putOnto(dir, onto) }

    /** The artwork in [dir] moved to [to] in what the gallery shows without it: the open stack's (taken into it), or the gallery's own. */
    fun moveArtwork(dir: String, to: Int, into: String?) = gallery { store.moveEntry(dir, to.toLong(), into) }

    /** A tap on a stack's cell: the gallery shows its artworks. */
    fun showStack(stack: GalleryItem) {
        if (!stack.isStack) return
        openStack = stack
        refresh()
    }

    /** Back from a stack's artworks to the gallery. */
    fun closeStack() {
        if (openStack == null) return
        openStack = null
        refresh()
    }

    private fun gallery(change: () -> Unit) {
        viewModelScope.launch {
            items = withContext(Dispatchers.IO) {
                runCatching(change).onFailure { Log.e(TAG, "changing the gallery", it) }
                listed()
            }
        }
    }

    private fun start(then: () -> Unit = {}, make: () -> Pair<CanvasSession, String>) {
        if (busy || session != null) return
        busy = true
        newCanvasOpen = false
        viewModelScope.launch {
            val made = withContext(Dispatchers.IO) {
                runCatching { make().also { it.first.openBrushes(brushesDir) } }.onFailure { Log.e(TAG, "opening an artwork", it) }.getOrNull()
            }
            busy = false
            if (made == null) return@launch
            released = CompletableDeferred()
            made.first.setLightInterface(lightInterface)
            applyInput(made.first)
            applyTouches(made.first)
            made.first.setBrushScaling(brushOnScreen)
            made.first.setFingerPressure(pressureSlider)
            made.first.setQuickshapePhone(true)
            made.first.setCloneHoldLock(true)
            made.first.useGradients(gradients)
            made.first.useColourHistory(colourHistory)
            giveKeptColours(made.first)
            session = made.first
            // brush files brought in while no canvas was open, in either interface
            addPendingBrushes()
            guide = made.first.guide()
            reference.open(made.first)
            timeLapse.open(made.first, made.second)
            panel = null
            screen = PocketScreen.Canvas(made.second)
            then()
            changed()
            keepSaved(made.first, made.second)
        }
    }

    /**
     * Keeps the artwork open as [s] saved in [dir]: a new one saved at once (it is in the gallery
     * from the start; one opened is there already), then by the core a few seconds after each
     * change, resting while the app is away; the autosave's failures told as they come, and what the
     * graphics couldn't do (a smudge there was no memory for, the device lost), as the tablet tells them.
     */
    private fun keepSaved(s: CanvasSession, dir: String) {
        if (!File(dir, "artwork.json").exists()) viewModelScope.launch { told(withContext(Dispatchers.IO) { runCatching { s.save(dir) }.exceptionOrNull() }) }
        s.startAutosave(dir)
        s.setShown(inFront)
        viewModelScope.launch {
            while (session === s) {
                delay(SAVE_FAILURE_POLL_MS)
                if (session === s) failuresToTell(s.takeSaveFailure(), s.takeFailure(), saveFailures).forEach(::tellSaving)
            }
        }
    }

    /** Whether the app is in front (started): away, the open canvas draws nothing and its autosave rests. */
    var inFront = true
        private set

    /** The app came to the front ([front]) or went away: the open canvas follows, its artwork saved as the app goes. */
    fun appInFront(front: Boolean) {
        if (front == inFront) return
        inFront = front
        val s = session ?: return
        s.setShown(front)
        val dir = (screen as? PocketScreen.Canvas)?.dir ?: return
        if (!front) viewModelScope.launch { told(withContext(Dispatchers.IO) { runCatching { s.save(dir) }.exceptionOrNull() }) }
    }

    /** The open artwork's failed saves, told once until one works again. */
    private val saveFailures = SaveFailures { saveFailureToTell(it) }

    /** What a save of the open artwork came to: [e] its failure (none: it worked), told once until a save works again. */
    private fun told(e: Throwable?) {
        e?.let { Log.e(TAG, "saving the artwork", it) }
        saveFailures.after(e?.let { it.message.orEmpty() })?.let(::tellSaving)
    }

    /**
     * A save's or the graphics' failure said, on whichever screen shows (the artwork may have been
     * left): in the notice, or by a Toast while the app is away (the notice would go unseen).
     */
    private fun tellSaving(words: String) {
        if (inFront) tell(words) else android.widget.Toast.makeText(getApplication<Application>(), words, android.widget.Toast.LENGTH_LONG).show()
    }

    /** Back: an open panel closes; else the canvas saves and goes back to the gallery. False on the gallery (the app goes). */
    fun back(): Boolean {
        // what is open over the canvas closes first, the newest first
        if (menu != null || alert != null) {
            if (alert != null) alert = null else menu = null
            return true
        }
        // QuickMenu: the name typed, a sub-list, Set Action, the list of menus, then the ring
        if (quick.back()) return true
        // text being edited: Edit style's sheet gives the keyboard back, then the edit ends, kept
        if (text.editing) {
            if (text.styleOpen) text.showKeyboard() else text.end(true)
            return true
        }
        // Share's card stops its export; its dialog and an animated export's screen close
        if (exports.progress != null || exports.pdfFor != null || exports.animated != null) {
            when {
                exports.progress != null -> exports.cancel()
                exports.pdfFor != null -> exports.pdfFor = null
                else -> exports.animated = null
            }
            return true
        }
        if (replaying || canvasInfoOpen || animationSettingsOpen || frameOptionsOpen || guideEditing || crop != null || copyPasteOpen || delaysOpen || brushScalingOpen || panel != null) {
            when {
                replaying -> replaying = false
                canvasInfoOpen -> canvasInfoOpen = false
                animationSettingsOpen -> animationSettingsOpen = false
                frameOptionsOpen -> frameOptionsOpen = false
                symmetryTypeOpen -> symmetryTypeOpen = false
                guideEditing -> when (guideBack(guideNode != null, guideKeypad)) {
                    GuideBack.Popover -> guideNode = null
                    GuideBack.Keypad -> guideKeypad = false
                    GuideBack.Editor -> closeGuideEditor(false)
                }
                crop != null -> endCrop(false)
                copyPasteOpen -> copyPasteOpen = false
                delaysOpen -> delaysOpen = false
                brushScalingOpen -> brushScalingOpen = false
                else -> open(null)
            }
            return true
        }
        // on the gallery, a stack's artworks shown go back to the gallery's own
        val canvas = screen as? PocketScreen.Canvas ?: return (openStack != null).also { if (it) closeStack() }
        val s = session ?: return true.also { leaveCanvas(canvas, null) }
        leaveSaving(canvas, s)
        return true
    }

    /**
     * Leaves [canvas], its artwork [s] saved first, as the tablet leaves: an artwork is never left
     * with work only in memory. A save that fails asks (the person may stay); once left and its
     * session let go, [after].
     */
    private fun leaveSaving(canvas: PocketScreen.Canvas, s: CanvasSession, after: (() -> Unit)? = null) {
        if (leaving) return
        stopPlaying()
        leaving = true
        viewModelScope.launch {
            val outcome = try {
                withContext(Dispatchers.IO) { s.saveToLeave(canvas.dir) }
            } finally {
                leaving = false
            }
            if (session !== s) return@launch
            when (val next = leaveNext(outcome) { if (session === s) leaveCanvas(canvas, s, after) }) {
                LeaveNext.Go -> {
                    told(null)
                    leaveCanvas(canvas, s, after)
                }
                // still open, kept saved again: the person chooses
                is LeaveNext.Ask -> alert = next.alert
                is LeaveNext.GoTelling -> {
                    leaveCanvas(canvas, s, after)
                    tell(next.words)
                }
            }
        }
    }

    /**
     * The other interface was picked (Prefs' Pocket / Full): the artwork open is saved and left as
     * Back leaves it, its session let go, then [then] hears its folder (none if the gallery showed),
     * for the other interface to open. A save that fails asks first, as Back does.
     */
    fun leaveForSwitch(then: (String?) -> Unit) {
        val canvas = screen as? PocketScreen.Canvas ?: return then(null)
        val s = session ?: return leaveCanvas(canvas, null) { then(canvas.dir) }
        leaveSaving(canvas, s) { then(canvas.dir) }
    }

    /** Opens the artwork saved in [dir] (one the other interface had open as it switched here); nothing if none is there or one is open. */
    fun openFolder(dir: String) {
        if (!File(dir, "artwork.json").isFile) return
        start { CanvasSession.open(dir) to dir }
    }

    /** The open artwork is being saved to leave it: Back waits. */
    private var leaving = false

    /**
     * Goes back from [canvas] to the gallery (or the stack it was opened from), its artwork [s]
     * saved there or left without saving: its brushes kept, its memory let go.
     */
    private fun leaveCanvas(canvas: PocketScreen.Canvas, s: CanvasSession?, after: (() -> Unit)? = null) {
        // a colour set without a change heard of yet, kept as the canvas goes
        if (s != null) keepColour(s)
        val waitFor = released
        screen = backFrom(canvas) ?: PocketScreen.Gallery
        session = null
        clusterExpanded = false
        barsBack?.cancel()
        settling?.cancel()
        guide = null
        stopPlaying()
        thumbJob?.cancel()
        animation = null
        animationFrameIds = emptyList()
        animationPlaces = emptyList()
        frameThumbs.clear()
        animationSettingsOpen = false
        frameOptionsOpen = false
        barsHidden = false
        reference.close()
        timeLapse.close()
        exports.close()
        replaying = false
        if (s != null) {
            viewModelScope.launch {
                withContext(Dispatchers.IO) {
                    // the autosave a failed save to leave started again ends (left without saving)
                    s.stopAutosave()
                    runCatching { s.keepBrushes(brushesDir) }.onFailure { Log.e(TAG, "keeping the brushes", it) }
                }
                // the session goes once its window has (the canvas view leaves with the screen)
                withTimeoutOrNull(RELEASE_WAIT_MS) { waitFor.await() }
                s.close()
                refresh()
                after?.invoke()
            }
        } else {
            after?.invoke()
        }
    }

    /** The canvas [s] opens on the colours kept for the app: the brush colour and the second. */
    private fun giveKeptColours(s: CanvasSession) {
        val rgb = openingRgb(keptColours.brush())
        s.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f)
        keptRgb = rgbOf(s.color())
        val second = secondRgbOf(keptColours.second())
        secondaryState = second
        s.setSecondaryColor(((second shr 16) and 0xFF) / 255f, ((second shr 8) and 0xFF) / 255f, (second and 0xFF) / 255f)
    }

    /** The open canvas [s]'s brush colour kept for the app, if it changed from what it was given or last kept with. */
    private fun keepColour(s: CanvasSession) {
        val now = rgbOf(s.color())
        val hsv = brushColourToKeep(now, keptRgb) ?: return
        keptRgb = now
        keptColours.keep(hsv, keptColours.mask())
    }

    /** The canvas's view let the session's window go. */
    fun canvasReleased() {
        released.complete(Unit)
    }

    override fun onCleared() {
        val s = session ?: return
        val dir = (screen as? PocketScreen.Canvas)?.dir ?: return
        runCatching { s.save(dir) }.onFailure { Log.e(TAG, "saving the artwork", it) }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val RELEASE_WAIT_MS = 5_000L
        const val MESSAGE_MS = 1_500L
        const val FRAME_MS = 16L
        const val THUMBS_AFTER_MS = 150L
        val FRAME_THUMB_SIDE = 132u
        const val SETTLE_MARGIN_NS = 50_000_000L
        const val SAVE_FAILURE_POLL_MS = 3_000L
    }
}

/**
 * Tells a run of failed saves once: the first failure's [words] for its reason (the storage full
 * told once by whichever save meets it first), nothing for the rest until a save works again.
 */
class SaveFailures(private val words: (String) -> String?) {
    private var failing = false

    /** A save worked ([reason] none) or failed for [reason]: what to tell, if anything. */
    fun after(reason: String?): String? {
        if (reason == null) {
            failing = false
            return null
        }
        if (failing) return null
        failing = true
        return words(reason)
    }
}

private val textFontsLock = Any()
private var textFontsAdded = false

/**
 * The phone's fonts handed to the core, and where it keeps the fonts imported, once a process
 * (text laid out before them shows nothing).
 */
private fun addTextFontsOnce(app: Application) = synchronized(textFontsLock) {
    if (!textFontsAdded) {
        addSystemTextFonts()
        runCatching { io.github.artcraftandroid.procraft.core.setTextFontFolder(File(app.filesDir, "fonts").path) }
        textFontsAdded = true
    }
}

/** Whether opening [p] ends the text being edited (kept): all but Colours, whose colour its letters take. */
fun textEndsFor(p: Panel): Boolean = p != Panel.Colours
