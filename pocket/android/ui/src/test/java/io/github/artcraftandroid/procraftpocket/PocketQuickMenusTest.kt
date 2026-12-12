package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.QuickAction
import io.github.artcraftandroid.procraft.core.QuickMenuSet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** QuickMenu's "+", rename, Delete and Set Action, and the colours read in capture 11, each held to the facts. */
class PocketQuickMenusTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"
    private fun argb(v: Long) = v.toInt()

    /** The core's keeping, as it does it (the core isn't loaded in these tests; its own tests hold the real one). */
    private object FakeCore : QuickCore {
        private fun named(n: Int) = QuickMenuSet("QuickMenu $n", List(6) { QuickAction.NONE }, List(6) { 0uL })
        override fun menus(saved: String?) = listOf(QuickMenuSet("QuickMenu 1", listOf(QuickAction.NEW_LAYER, QuickAction.FLIP_HORIZONTAL, QuickAction.COPY, QuickAction.MERGE_DOWN, QuickAction.CLEAR_LAYER, QuickAction.FLIP_VERTICAL), List(6) { 0uL }))
        override fun saved(menus: List<QuickMenuSet>) = menus.joinToString("\n") { it.name }
        override fun addedFirst(menus: List<QuickMenuSet>): List<QuickMenuSet> {
            var n = menus.size + 1
            while (menus.any { it.name == "QuickMenu $n" }) n++
            return listOf(named(n)) + menus
        }
        override fun renamed(menus: List<QuickMenuSet>, row: Int, name: String) =
            if (name.isBlank()) menus else menus.toMutableList().also { it[row] = it[row].copy(name = name.trim()) }
        override fun activeAfter(active: Int, removed: Int) = if (removed < active) active - 1 else if (removed == active) 0 else active
    }

    private fun quick(): Pair<PocketQuick, MutableList<Pair<String, Int>>> {
        val kept = mutableListOf<Pair<String, Int>>()
        return PocketQuick(null, 0, { s, a -> kept += s to a }, FakeCore) to kept
    }

    @Test
    fun plusAddsAMenuAtTheTopWithSixNoActionButtonsAndTheOneInUseStays() {
        val (q, kept) = quick()
        q.openMenu()
        q.openList()
        assertTrue(q.marked)
        q.add()
        assertEquals(listOf("QuickMenu 2", "QuickMenu 1"), q.menus.map { it.name })
        assertEquals(List(6) { QuickAction.NONE }, q.menus[0].slots)
        // "QuickMenu 1" still on the hexagon, now second; no row blue until the list opens again
        assertEquals(1, q.active)
        assertEquals("QuickMenu 1", q.menu?.name)
        assertFalse(q.marked)
        assertTrue(q.listOpen)
        assertEquals("QuickMenu 2\nQuickMenu 1" to 1, kept.last())
        q.closeList()
        q.openList()
        assertTrue(q.marked)
        // a tap on another row makes it the one in use at once, the card staying open
        q.tapRow(0)
        assertEquals(0, q.active)
        assertTrue(q.listOpen && q.marked)
        assertEquals(0, kept.last().second)
    }

    @Test
    fun aTapOnTheNameInUseTypesItInPlaceAndAnEmptyNameKeepsTheOld() {
        val (q, _) = quick()
        q.openMenu()
        q.add()
        q.openList()
        // the one in use (row 1) edits at one tap, blue or not; another row only becomes the one in use
        q.tapRow(1)
        assertEquals(1, q.renaming)
        q.rename(1, "")
        assertEquals("QuickMenu 1", q.menus[1].name)
        assertNull(q.renaming)
        q.tapRow(1)
        q.rename(1, "  Inks ")
        assertEquals("Inks", q.menus[1].name)
        assertEquals(1, q.active)
    }

    @Test
    fun aSwipedRowsDeleteGoesAtOnceAndTheTopMenuIsInUse() {
        val (q, _) = quick()
        q.openMenu()
        q.add()
        q.add()
        q.openList()
        assertEquals(listOf("QuickMenu 3", "QuickMenu 2", "QuickMenu 1"), q.menus.map { it.name })
        assertEquals(2, q.active)
        // a tap while a row is swiped only closes the swipe
        q.swiped = 0
        q.tapRow(1)
        assertNull(q.swiped)
        assertEquals(2, q.active)
        // deleting another keeps the one in use
        q.swiped = 0
        q.delete(0)
        assertEquals(listOf("QuickMenu 2", "QuickMenu 1"), q.menus.map { it.name })
        assertEquals("QuickMenu 1", q.menu?.name)
        // deleting the one in use: the one left at the top, not blue until the card opens again
        q.delete(1)
        assertEquals(listOf("QuickMenu 2"), q.menus.map { it.name })
        assertEquals(0, q.active)
        assertFalse(q.marked)
        // never the last one
        q.delete(0)
        assertEquals(1, q.menus.size)
        // the next added is "QuickMenu 2" again when it's free
        val (r, _) = quick()
        r.add()
        r.delete(0)
        r.add()
        assertEquals("QuickMenu 2", r.menus[0].name)
    }

    @Test
    fun setActionSetsTheButtonWithoutRunningItAndKeepsQuickMenuUp() {
        val (q, _) = quick()
        q.openMenu()
        q.press(2)
        assertEquals(2, q.held)
        q.openSetAction(2)
        assertEquals(QuickPage.Actions, q.page)
        q.openPage(QuickPage.Adjustments)
        assertEquals("Adjustments", quickPageTitle(q.page))
        q.pick(QuickAction.HSB)
        assertEquals(QuickAction.HSB, q.menu?.slots?.get(2))
        assertNull(q.setting)
        assertNull(q.held)
        assertTrue(q.open)
        // a brush: the button keeps its key
        q.openSetAction(4)
        q.openPage(QuickPage.Sets)
        q.openPage(QuickPage.Brushes(3))
        assertEquals("Brushes", quickPageTitle(q.page))
        q.pick(QuickAction.BRUSHES, 77uL)
        assertEquals(QuickAction.BRUSHES, q.menu?.slots?.get(4))
        assertEquals(77uL, q.menu?.brushes?.get(4))
        // another action there drops the brush; a tap beside the card changes nothing
        q.openSetAction(4)
        q.pick(QuickAction.UNDO)
        assertEquals(0uL, q.menu?.brushes?.get(4))
        q.openSetAction(0)
        q.closeSetAction()
        assertEquals(QuickAction.NEW_LAYER, q.menu?.slots?.get(0))
        // a short tap: let go before the hold, the button isn't blue
        q.press(1)
        q.letGo(1)
        assertNull(q.held)
    }

    @Test
    fun backClosesTheInnermostFirst() {
        val (q, _) = quick()
        assertFalse(q.back())
        q.openMenu()
        q.openSetAction(1)
        q.openPage(QuickPage.Sets)
        q.openPage(QuickPage.Brushes(2))
        assertTrue(q.back())
        assertEquals(QuickPage.Sets, q.page)
        assertTrue(q.cameBack)
        assertTrue(q.back())
        assertEquals(QuickPage.Actions, q.page)
        assertTrue(q.back())
        assertNull(q.setting)
        assertTrue(q.open)
        q.openList()
        q.tapRow(0)
        assertEquals(0, q.renaming)
        assertTrue(q.back())
        assertNull(q.renaming)
        assertTrue(q.listOpen)
        assertTrue(q.back())
        assertFalse(q.listOpen)
        assertTrue(q.open)
        assertTrue(q.back())
        assertFalse(q.open)
        assertEquals(listOf(QuickBack.Rename, QuickBack.SubList, QuickBack.SetAction, QuickBack.List, QuickBack.Menu), listOf(
            quickBack(true, true, false, QuickPage.Actions, true),
            quickBack(true, false, true, QuickPage.Adjustments, false),
            quickBack(true, false, true, QuickPage.Actions, false),
            quickBack(true, true, false, QuickPage.Actions, false),
            quickBack(true, false, false, QuickPage.Actions, false),
        ))
        // the canvas's Back asks QuickMenu first
        assertTrue(File("$dir/PocketViewModel.kt").readText().contains("if (quick.back()) return true"))
    }

    @Test
    fun theCardsAreAsMeasured() {
        val s = QuickMenuSize
        // 240 x 300 on the menu's middle (195, 422): x 75-315, y 272-572; the eased corner 34.2
        assertEquals(240f, s.ListWidth.value, 0f)
        assertEquals(300f, s.ListHeight.value, 0f)
        assertEquals(272f, 422f - s.ListHeight.value / 2, 0f)
        assertEquals(34.2f, s.ListCorner.value, 0f)
        // rows full capsules 224 x 48 from x 83, the first at 327, 50 apart
        assertEquals(83f, 75f + s.RowX.value, 0f)
        assertEquals(24f, s.RowCorner.value, 0f)
        assertEquals(s.RowHeight.value / 2, s.RowCorner.value, 0f)
        assertEquals(327f, 272f + s.ListTop.value + s.ListInset.value, 0f)
        assertEquals(50f, s.RowPitch.value, 0f)
        // Set Action's list in y 325-564
        assertEquals(325f, 272f + s.ListTop.value, 0f)
        assertEquals(564f, 272f + s.ListTop.value + s.SetListHeight.value, 0f)
        // the red Delete: x 239.5-302.7, y 329-371
        val deleteLeft = 75f + (s.ListWidth - s.RowX - s.DeleteEnd - s.DeleteWidth).value
        assertEquals(239.5f, deleteLeft, 0.3f)
        assertEquals(302.7f, deleteLeft + s.DeleteWidth.value, 0.3f)
        assertEquals(329f, 327f + s.DeleteTop.value, 0.01f)
        assertEquals(371f, 327f + (s.DeleteTop + s.DeleteHeight).value, 0.01f)
        // the chevron's ink 11.7 in from the row's right end; the "+" ink a 21.3 square at 274.3, 290.3
        assertEquals(11.7f, s.ChevronEnd.value + s.Chevron.value * 8f / 24f, 0.1f)
        assertEquals(274.3f, 75f + s.ListPlusX.value + s.ListPlus.value * 4f / 24f, 0.1f)
        assertEquals(21.3f, s.ListPlus.value * 16f / 24f, 0.1f)
        // the back chevron's ink x 93-104.7, y 291-311
        assertEquals(93f, 75f + s.BackX.value + s.Back.value * 8f / 24f, 0.1f)
        assertEquals(20f, s.Back.value * 14f / 24f, 0.2f)
        // top, bottom and middle hide behind a card; the four sides stay
        assertEquals(listOf(false, true, true, false, true, true), (0 until 6).map { quickSlotShows(it, true) })
        assertTrue((0 until 6).all { quickSlotShows(it, false) })
        // the hold: blue within 0.4 s, the card at 0.5 s, fading in over 0.2 s
        assertEquals(500L, s.HoldMs)
        assertEquals(400, s.HeldFadeMs)
        assertEquals(200, s.CardFadeMs)
    }

    @Test
    fun setActionsListOpensWithItsBlueRowWhereMeasured() {
        // opened by a hold: the row's top 56 under the list's (381 for the list's 325)
        val at = quickListScroll(30, 56, back = false)
        assertEquals(381f, 325f + 2f + 30 * 50f - at, 0.01f)
        // back from a sub-list: mid-list, 423
        assertEquals(423f, 325f + 2f + 30 * 50f - quickListScroll(30, 56, back = true), 0.01f)
        // the first rows can't scroll above the top, the last not past the end
        assertEquals(0f, quickListScroll(0, 56, back = false), 0f)
        val end = quickListHeight(56) - 239f
        assertEquals(end, quickListScroll(55, 56, back = true), 0.01f)
        assertEquals(2f + 55 * 50f + 48f + 2f, quickListHeight(56), 0.01f)
        // a sub-list's chevron goes up a level
        assertEquals(QuickPage.Sets, quickPageUp(QuickPage.Brushes(4)))
        assertEquals(QuickPage.Actions, quickPageUp(QuickPage.Sets))
        assertEquals(QuickPage.Actions, quickPageUp(QuickPage.Adjustments))
        assertEquals("Brush Set", quickPageTitle(QuickPage.Sets))
        assertEquals("Set Action", quickPageTitle(QuickPage.Actions))
    }

    @Test
    fun quickMenusColoursSwapOnTheLightInterface() {
        val l = quickColours(true)
        assertEquals(argb(0xFFE2E2E2), l.button.toArgb())
        assertEquals(argb(0xFF0F0F0F), l.buttonInk.toArgb())
        assertEquals(argb(0xFF7A7B7A), l.middle.toArgb())
        assertEquals(argb(0xFFF6F6F6), l.middleInk.toArgb())
        assertEquals(argb(0xFF373737), l.title.toArgb())
        assertEquals(argb(0xFF5B5C5B), l.plus.toArgb())
        assertEquals(argb(0xFFECECEC), l.row.toArgb())
        assertEquals(argb(0xFF000000), l.rowInk.toArgb())
        assertEquals(argb(0xFF1973C6), l.placeholder.toArgb())
        assertEquals(argb(0xFFFE383B), l.delete.toArgb())
        val d = quickColours(false)
        assertEquals(argb(0xFF343434), d.row.toArgb())
        assertEquals(argb(0xFFC0C0C0), d.rowInk.toArgb())
        assertEquals(argb(0xFF4498FB), d.placeholder.toArgb())
        assertEquals(argb(0xFFFE4245), d.delete.toArgb())
        assertEquals(argb(0xFFBFBFBF), d.plus.toArgb())
        // the light card's shadow: half its alpha at the edge, #E2 over white
        assertEquals(226f, (1f - QuickMenuSize.ShadowAlpha / 2f) * 255f, 1f)
    }

    @Test
    fun longWordsShrinkToFitOnOneLineDownTo57Percent() {
        // the longest the phone shows: about 180 across at 15 here, 172 there; it reads 98 wide at 57%
        val size = quickLabelSize(180.dp)
        val wide = 180f * size / 15f
        println("180 at 15: size %.2f (%.0f%%), %.1f wide".format(size, size / 15f * 100f, wide))
        assertTrue(wide <= 98.01f && wide >= 97.9f)
        assertEquals(98f * 15f / 172f / 15f, QuickMenuSize.LabelLeast, 0.005f)
        // "Flip horizontally" as before: 90
        assertEquals(90f, 110f * quickLabelSize(110.dp) / 15f, 0.01f)
        assertEquals(15f, quickLabelSize(80.dp), 0f)
    }

    @Test
    fun eachButtonRunsWhatPocketHas() {
        assertEquals(QuickRun.Nothing, quickRun(QuickAction.NONE))
        assertEquals(QuickRun.PressureSlider, quickRun(QuickAction.BRUSH_PRESSURE_SLIDER))
        assertEquals(QuickRun.Adjustment, quickRun(QuickAction.HSB))
        assertEquals(QuickRun.Adjustment, quickRun(QuickAction.LIQUIFY))
        assertEquals(QuickRun.Brushes, quickRun(QuickAction.BRUSHES))
        assertEquals(QuickRun.Guide2d, quickRun(QuickAction.GUIDE2D))
        assertEquals(QuickRun.FullScreen, quickRun(QuickAction.INTERFACE))
        assertEquals(Adjustment.LIQUIFY, quickAdjustment(QuickAction.LIQUIFY) { null })
        assertEquals(Adjustment.CLONE, quickAdjustment(QuickAction.CLONE) { null })
        assertEquals(Adjustment.BLOOM, quickAdjustment(QuickAction.BLOOM) { Adjustment.BLOOM })
        // the one DEVIATIONS lists as doing nothing yet (the rest: PocketQuickActionsTest)
        assertEquals(QuickRun.Nothing, quickRun(QuickAction.RECOLOR))
        assertEquals(QuickRun.Solo, quickRun(QuickAction.SOLO))
        val deviations = File("../../DEVIATIONS.md").readText()
        assertTrue(deviations.contains("Recolor does nothing yet"))
        assertFalse(deviations.contains("Set Action lists what Pocket can't do yet"))
        assertFalse(deviations.contains("the list's \"+\" is drawn but adds nothing"))
        // a hold sets, a tap runs: the capsule reads the hold, the menu runs the button
        val ui = File("$dir/PocketQuickMenu.kt").readText()
        assertTrue(ui.contains("withTimeoutOrNull(s.HoldMs)"))
        assertTrue(ui.contains("vm.runQuickSlot(slot)"))
    }

    @Test
    fun aStacksDeleteAsksAboutTheGroupAndAnArtworksStaysAsItWas() {
        val stack = cellDeleteAlert(true) {}
        assertEquals("Delete this group?", stack.title)
        assertEquals("Are you sure you want to delete these artworks?\nThis cannot be undone.", stack.message)
        val one = cellDeleteAlert(false) {}
        assertEquals("Delete this artwork?", one.title)
        assertEquals("You can't undo this.", one.message)
        assertEquals(alertChoices(one), alertChoices(stack))
    }

    @Test
    fun theExportRimsAreLitFromTheUpperLeft() {
        val d = AnimatedExportDark
        val stops = diagonalRimStops(d.CancelRim, d.CancelRimBright, d.CancelRimDim)
        // a sweep runs clockwise from 3 o'clock: the lower right at 1/8, the upper left at 5/8
        assertEquals(d.CancelRimBright, stops.first { it.first == 0.125f }.second)
        assertEquals(d.CancelRimBright, stops.first { it.first == 0.625f }.second)
        assertEquals(d.CancelRimDim, stops.first { it.first == 0.375f }.second)
        assertEquals(d.CancelRimDim, stops.first { it.first == 0.875f }.second)
        assertTrue(listOf(0f, 0.25f, 0.5f, 0.75f, 1f).all { a -> stops.first { it.first == a }.second == d.CancelRim })
        assertEquals(argb(0xFF424242), d.CancelRimBright.toArgb())
        assertEquals(argb(0xFF262626), d.CancelRimDim.toArgb())
        assertEquals(argb(0xFF00F8FE), d.ExportRimBright.toArgb())
        assertEquals(argb(0xFF00A8FE), d.ExportRimDim.toArgb())
        assertTrue(File("$dir/PocketExport.kt").readText().contains("diagonalRim(d.ExportRim, d.ExportRimBright, d.ExportRimDim)"))
    }

    @Test
    fun theGuidePillAndTheDarkStudioTakeTheirReadings() {
        assertEquals(argb(0xFF292929), GuideDark.Pill.toArgb())
        assertEquals(argb(0xFFF3F3F3), GuideDark.PillInk.toArgb())
        val d = StudioDark
        assertEquals(argb(0xFF313131), d.tick.toArgb())
        assertEquals(argb(0xFF353535), d.kindsTrack.toArgb())
        assertEquals(argb(0xFFC0C0C0), d.kindsText.toArgb())
        // the thumb's shadow: 32% black at its edge (half the layer's alpha), a Gaussian of 0.8 that is gone by 2 pt
        assertEquals(0.32f, d.shadow.alpha / 2f, 0.01f)
        val sigma = d.shadowSigma!!.value
        val at = { pt: Float -> d.shadow.alpha * (1f - phi(pt / sigma)) }
        println("thumb shadow: %.3f at 0.33, %.3f at 1, %.3f at 2 (read .23, .065, ~0)".format(at(0.33f), at(1f), at(2f)))
        assertEquals(0.23f, at(0.33f), 0.04f)
        assertTrue(at(2f) < 0.01f)
        assertEquals(StudioLight.shadowSigma, null)
        assertEquals(Color(0xFF313131), d.tick)
    }

    /** The standard normal's distribution (Abramowitz-Stegun). */
    private fun phi(x: Float): Float {
        val t = 1.0 / (1.0 + 0.2316419 * kotlin.math.abs(x))
        val d = 0.3989423 * kotlin.math.exp(-x * x / 2.0)
        val p = d * t * (0.3193815 + t * (-0.3565638 + t * (1.781478 + t * (-1.821256 + t * 1.330274))))
        return (if (x >= 0) 1.0 - p else p).toFloat()
    }
}
