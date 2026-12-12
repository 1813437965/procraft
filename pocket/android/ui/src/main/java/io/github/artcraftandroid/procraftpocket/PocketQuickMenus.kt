package io.github.artcraftandroid.procraftpocket

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.artcraftandroid.procraft.core.QuickAction
import io.github.artcraftandroid.procraft.core.QuickMenuSet

/** What the Set Action card shows: the actions, the adjustments, the brush sets, or one set's brushes. */
sealed interface QuickPage {
    data object Actions : QuickPage
    data object Adjustments : QuickPage
    data object Sets : QuickPage
    data class Brushes(val set: Int) : QuickPage
}

/** The page a sub-list's back chevron (or Back) goes to: a set's brushes to the sets, the rest to the actions. */
fun quickPageUp(page: QuickPage): QuickPage = if (page is QuickPage.Brushes) QuickPage.Sets else QuickPage.Actions

/** A sub-list's title in place of "Set Action": "Adjustments", "Brush Set" (the sets), "Brushes" (a set's). */
fun quickPageTitle(page: QuickPage): String = when (page) {
    QuickPage.Actions -> "Set Action"
    QuickPage.Adjustments -> "Adjustments"
    QuickPage.Sets -> "Brush Set"
    is QuickPage.Brushes -> "Brushes"
}

/** What Back closes with QuickMenu open: the name being typed, a sub-list, the Set Action card, the list of menus, then QuickMenu. */
enum class QuickBack { Rename, SubList, SetAction, List, Menu }

/** What Back closes first, innermost first (none: QuickMenu isn't open). */
fun quickBack(open: Boolean, list: Boolean, setting: Boolean, page: QuickPage, renaming: Boolean): QuickBack? = when {
    !open -> null
    renaming -> QuickBack.Rename
    setting && page != QuickPage.Actions -> QuickBack.SubList
    setting -> QuickBack.SetAction
    list -> QuickBack.List
    else -> QuickBack.Menu
}

/** What a tap on a row of the list of menus does. */
enum class QuickRowTap { CloseSwipe, Rename, Choose }

/**
 * A tap on row [row]: with a row swiped open it only closes that; on the menu in use it types its
 * name (one tap, even when the row isn't blue after a reload); on another it makes that the one in use.
 */
fun quickRowTap(row: Int, active: Int, swiped: Int?): QuickRowTap = when {
    swiped != null -> QuickRowTap.CloseSwipe
    row == active -> QuickRowTap.Rename
    else -> QuickRowTap.Choose
}

/**
 * Set Action's list scrolled (points) so the row of [index] shows: its top [QuickMenuSize.HeldRowTop]
 * under the list's top when a hold opened it, mid-list ([QuickMenuSize.BackRowTop]) when coming back
 * from a sub-list; never past either end of [rows] rows.
 */
fun quickListScroll(index: Int, rows: Int, back: Boolean): Float {
    val s = QuickMenuSize
    if (index < 0) return 0f
    val top = s.ListInset.value + index * s.RowPitch.value
    val wanted = top - (if (back) s.BackRowTop else s.HeldRowTop).value
    val most = (quickListHeight(rows) - s.SetListHeight.value).coerceAtLeast(0f)
    return wanted.coerceIn(0f, most)
}

/** All of a list of [rows] rows, in points: an inset at each end, the rows a pitch apart. */
fun quickListHeight(rows: Int): Float {
    val s = QuickMenuSize
    return if (rows <= 0) 0f else s.ListInset.value * 2 + (rows - 1) * s.RowPitch.value + s.RowHeight.value
}

/**
 * QuickMenu's menus and what is open of them. The menus, kept as the shared core keeps them, newest
 * "+" at the top; the one in use kept by its place. Set Action sets a button of the menu in use.
 */
class PocketQuick(saved: String?, active: Int, private val keep: (String, Int) -> Unit, private val core: QuickCore = QuickCore.Shared) {
    var menus by mutableStateOf(core.menus(saved))
        private set

    /** The menu in use: its six buttons on the hexagon, its name in the middle. */
    var active by mutableIntStateOf(active.coerceIn(0, (menus.size - 1).coerceAtLeast(0)))
        private set

    /** The ring is up over the canvas. */
    var open by mutableStateOf(false)
        private set

    /** The list of menus is open over the ring. */
    var listOpen by mutableStateOf(false)
        private set

    /** The menu in use shows blue in the list; not right after "+" or a Delete (the list reloads without it) until it opens again. */
    var marked by mutableStateOf(true)
        private set

    /** The row whose name is being typed, and the row swiped open to its Delete. */
    var renaming by mutableStateOf<Int?>(null)
        private set
    var swiped by mutableStateOf<Int?>(null)

    /** The button held (blue), and the one the Set Action card sets, while it is up; its page. */
    var held by mutableStateOf<Int?>(null)
        private set
    var setting by mutableStateOf<Int?>(null)
        private set
    var page by mutableStateOf<QuickPage>(QuickPage.Actions)
        private set

    /** Set Action's list came back from a sub-list (its blue row at the list's middle, not near its top). */
    var cameBack by mutableStateOf(false)
        private set

    val menu: QuickMenuSet? get() = menus.getOrNull(active) ?: menus.firstOrNull()

    fun openMenu() {
        closeAll()
        open = true
    }

    fun close() = closeAll()

    private fun closeAll() {
        open = false
        listOpen = false
        renaming = null
        swiped = null
        held = null
        setting = null
        page = QuickPage.Actions
    }

    /** The middle's tap: the list of menus, the one in use blue again. */
    fun openList() {
        listOpen = true
        marked = true
        renaming = null
        swiped = null
    }

    /** A tap beside the list: it closes, QuickMenu staying up. */
    fun closeList() {
        listOpen = false
        renaming = null
        swiped = null
    }

    /** "+": a new menu at the top, "QuickMenu N", six No Action buttons; the one in use stays (its row not blue now). */
    fun add() {
        menus = core.addedFirst(menus)
        active += 1
        marked = false
        swiped = null
        renaming = null
        kept()
    }

    fun tapRow(row: Int) {
        if (row !in menus.indices) return
        when (quickRowTap(row, active, swiped)) {
            QuickRowTap.CloseSwipe -> swiped = null
            QuickRowTap.Rename -> renaming = row
            QuickRowTap.Choose -> {
                active = row
                marked = true
                renaming = null
                kept()
            }
        }
    }

    /** Return: the name typed (an empty one keeps the old name). */
    fun rename(row: Int, name: String) {
        if (row in menus.indices) menus = core.renamed(menus, row, name)
        renaming = null
        kept()
    }

    fun cancelRename() {
        renaming = null
    }

    /** Delete (no alert): the menu goes; if it was the one in use, the one left at the top is. Never the last one. */
    fun delete(row: Int) {
        swiped = null
        if (menus.size < 2 || row !in menus.indices) return
        menus = menus.toMutableList().also { it.removeAt(row) }
        active = core.activeAfter(active, row).coerceIn(0, menus.size - 1)
        marked = false
        renaming = null
        kept()
    }

    /** A button pressed: it turns blue; let go soon, it was a tap ([letGo]). */
    fun press(slot: Int) {
        held = slot
    }

    fun letGo(slot: Int) {
        if (held == slot && setting != slot) held = null
    }

    /** Held long enough: Set Action for button [slot], its current action blue in the flat list. */
    fun openSetAction(slot: Int) {
        held = slot
        setting = slot
        page = QuickPage.Actions
        cameBack = false
    }

    /** A sub-list (Adjustments, the brush sets, a set's brushes). */
    fun openPage(p: QuickPage) {
        page = p
    }

    /** The back chevron: up a level, the list's blue row then mid-list. */
    fun pageUp() {
        page = quickPageUp(page)
        cameBack = true
    }

    /** A tap beside the Set Action card: it closes, nothing changed. */
    fun closeSetAction() {
        setting = null
        held = null
        page = QuickPage.Actions
    }

    /** An action (or a brush's [brush] key with Select brush) picked: the button takes it, not run; the card closes, the ring stays. */
    fun pick(action: QuickAction, brush: ULong = 0uL) {
        val slot = setting ?: return
        val menu = menu ?: return
        if (slot in menu.slots.indices) {
            val slots = menu.slots.toMutableList().also { it[slot] = action }
            val brushes = MutableList(menu.slots.size) { menu.brushes.getOrElse(it) { 0uL } }.also { it[slot] = if (action == QuickAction.BRUSHES) brush else 0uL }
            menus = menus.toMutableList().also { it[active.coerceIn(0, menus.size - 1)] = menu.copy(slots = slots, brushes = brushes) }
            kept()
        }
        closeSetAction()
    }

    /** Back with QuickMenu open: the innermost thing closes; false when it isn't open. */
    fun back(): Boolean {
        when (quickBack(open, listOpen, setting != null, page, renaming != null)) {
            null -> return false
            QuickBack.Rename -> renaming = null
            QuickBack.SubList -> pageUp()
            QuickBack.SetAction -> closeSetAction()
            QuickBack.List -> closeList()
            QuickBack.Menu -> closeAll()
        }
        return true
    }

    private fun kept() = keep(core.saved(menus), active)
}

/** The shared core's keeping of QuickMenus (a stand-in in tests, where the core isn't loaded). */
interface QuickCore {
    fun menus(saved: String?): List<QuickMenuSet>
    fun saved(menus: List<QuickMenuSet>): String
    fun addedFirst(menus: List<QuickMenuSet>): List<QuickMenuSet>
    fun renamed(menus: List<QuickMenuSet>, row: Int, name: String): List<QuickMenuSet>
    fun activeAfter(active: Int, removed: Int): Int

    object Shared : QuickCore {
        override fun menus(saved: String?) = io.github.artcraftandroid.procraft.core.quickMenus(saved, null)
        override fun saved(menus: List<QuickMenuSet>) = io.github.artcraftandroid.procraft.core.quickMenusSaved(menus)
        override fun addedFirst(menus: List<QuickMenuSet>) = io.github.artcraftandroid.procraft.core.quickMenuAddedFirst(menus)
        override fun renamed(menus: List<QuickMenuSet>, row: Int, name: String) =
            io.github.artcraftandroid.procraft.core.quickMenuRenamed(menus, row.toUInt(), name)
        override fun activeAfter(active: Int, removed: Int) =
            io.github.artcraftandroid.procraft.core.quickMenuActiveAfterTop(active.toUInt(), removed.toUInt()).toInt()
    }
}

/** What a QuickMenu button runs in Pocket; [QuickRun.Nothing] for No Action and what Pocket has no feature for yet (DEVIATIONS: Recolor). */
enum class QuickRun {
    NewLayer, FlipHorizontal, FlipVertical, ClearLayer, MergeDown, DuplicateLayer, DeleteLayer, LayerVisibility,
    Copy, CopyCanvas, Cut, Paste, Clipboard, Undo, Redo, Paint, Smudge, Erase,
    Brushes, Layers, Colours, Adjustments, Selection, Transform, Adjustment, AddText,
    PressureSlider, ProjectCanvas, Reference, AnimationAssist, PageAssist, FullScreen, BrushScaling,
    Guide2d, GuideIsometric, GuidePerspective, GuideSymmetry,
    ActualSize, AlphaLock, DrawingAssist, Eyedropper, FillLayer, LayerOpacity, NextFrame, PreviousFrame, OnionSkin,
    PreviousBrush, PreviousColour, QuickShapeHold, QuickShapeStroke, SelectContents, Solo, Nothing,
}

/** What button action [a] runs (see [QuickRun]). */
fun quickRun(a: QuickAction): QuickRun = when (a) {
    QuickAction.NEW_LAYER -> QuickRun.NewLayer
    QuickAction.FLIP_HORIZONTAL -> QuickRun.FlipHorizontal
    QuickAction.FLIP_VERTICAL -> QuickRun.FlipVertical
    QuickAction.CLEAR_LAYER -> QuickRun.ClearLayer
    QuickAction.MERGE_DOWN -> QuickRun.MergeDown
    QuickAction.DUPLICATE_LAYER -> QuickRun.DuplicateLayer
    QuickAction.DELETE_LAYER -> QuickRun.DeleteLayer
    QuickAction.LAYER_VISIBILITY -> QuickRun.LayerVisibility
    QuickAction.COPY -> QuickRun.Copy
    QuickAction.COPY_CANVAS -> QuickRun.CopyCanvas
    QuickAction.CUT -> QuickRun.Cut
    QuickAction.PASTE -> QuickRun.Paste
    QuickAction.COPY_PASTE_MENU -> QuickRun.Clipboard
    QuickAction.UNDO -> QuickRun.Undo
    QuickAction.REDO -> QuickRun.Redo
    QuickAction.PAINT -> QuickRun.Paint
    QuickAction.SMUDGE -> QuickRun.Smudge
    QuickAction.ERASE -> QuickRun.Erase
    QuickAction.BRUSHES -> QuickRun.Brushes
    QuickAction.LAYERS -> QuickRun.Layers
    QuickAction.COLORS -> QuickRun.Colours
    QuickAction.ADJUSTMENTS -> QuickRun.Adjustments
    QuickAction.SELECTION -> QuickRun.Selection
    QuickAction.TRANSFORM -> QuickRun.Transform
    QuickAction.ADD_TEXT -> QuickRun.AddText
    QuickAction.BRUSH_PRESSURE_SLIDER -> QuickRun.PressureSlider
    QuickAction.PROJECT_CANVAS -> QuickRun.ProjectCanvas
    QuickAction.REFERENCE -> QuickRun.Reference
    QuickAction.ANIMATION_ASSIST -> QuickRun.AnimationAssist
    QuickAction.PAGE_ASSIST -> QuickRun.PageAssist
    QuickAction.INTERFACE -> QuickRun.FullScreen
    QuickAction.BRUSH_SCALING -> QuickRun.BrushScaling
    QuickAction.GUIDE2D -> QuickRun.Guide2d
    QuickAction.GUIDE_ISOMETRIC -> QuickRun.GuideIsometric
    QuickAction.GUIDE_PERSPECTIVE -> QuickRun.GuidePerspective
    QuickAction.GUIDE_SYMMETRY -> QuickRun.GuideSymmetry
    QuickAction.ACTUAL_SIZE -> QuickRun.ActualSize
    QuickAction.ALPHA_LOCK -> QuickRun.AlphaLock
    QuickAction.DRAWING_ASSIST -> QuickRun.DrawingAssist
    QuickAction.EYEDROPPER -> QuickRun.Eyedropper
    QuickAction.FILL_LAYER -> QuickRun.FillLayer
    QuickAction.LAYER_OPACITY -> QuickRun.LayerOpacity
    QuickAction.NEXT_FRAME -> QuickRun.NextFrame
    QuickAction.PREVIOUS_FRAME -> QuickRun.PreviousFrame
    QuickAction.ONION_SKIN -> QuickRun.OnionSkin
    QuickAction.PREVIOUS_BRUSH -> QuickRun.PreviousBrush
    QuickAction.SWAP_COLORS -> QuickRun.PreviousColour
    // "QuickShape" turns QuickShape on a held stroke on or off; "QuickShape stroke" snaps the last stroke
    QuickAction.QUICKSHAPE_ON -> QuickRun.QuickShapeHold
    QuickAction.QUICKSHAPE -> QuickRun.QuickShapeStroke
    QuickAction.SELECT_LAYER -> QuickRun.SelectContents
    QuickAction.SOLO -> QuickRun.Solo
    QuickAction.LIQUIFY, QuickAction.CLONE, QuickAction.BLOOM, QuickAction.CHROMATIC_ABERRATION, QuickAction.COLOR_BALANCE,
    QuickAction.CURVES, QuickAction.GAUSSIAN_BLUR, QuickAction.GLITCH, QuickAction.GRADIENT_MAP, QuickAction.HALFTONE,
    QuickAction.HSB, QuickAction.MOTION_BLUR, QuickAction.NOISE, QuickAction.PERSPECTIVE_BLUR, QuickAction.SHARPEN -> QuickRun.Adjustment
    else -> QuickRun.Nothing
}

/** The adjustment an adjustment's button opens (Liquify and Clone are among Pocket's adjustments too). */
fun quickAdjustment(a: QuickAction, shared: (QuickAction) -> io.github.artcraftandroid.procraft.core.Adjustment?): io.github.artcraftandroid.procraft.core.Adjustment? = when (a) {
    QuickAction.LIQUIFY -> io.github.artcraftandroid.procraft.core.Adjustment.LIQUIFY
    QuickAction.CLONE -> io.github.artcraftandroid.procraft.core.Adjustment.CLONE
    else -> shared(a)
}
