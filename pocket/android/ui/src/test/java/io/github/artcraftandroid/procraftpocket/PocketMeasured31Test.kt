package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.GradientInfo
import io.github.artcraftandroid.procraft.core.GradientStop
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The phone's 12-11 captures (pocket-capture-10), each held to what it replaced. Points on a 390 x 844 phone. */
class PocketMeasured31Test {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"
    private fun argb(v: Long) = v.toInt()

    @Test
    fun aGradientStopIs40AcrossAnd44WhilePressed() {
        assertEquals(40f, stopDiameter(false).value, 0f)
        assertEquals(44f, stopDiameter(true).value, 0f)
        // a pressed stop fills the bar's height
        assertEquals(AdjustSize.Bar.value, stopDiameter(true).value, 0f)
        // the end stops' middles stay 22 in from the bar's ends
        assertEquals(22f, stopCentre(0f).value, 0.01f)
        assertEquals(AdjustSize.EditorWidth.value - 22f, stopCentre(1f).value, 0.01f)
    }

    @Test
    fun holdingAStopOffersDeleteInOneRowCentredOnItOnlyWithThreeStops() {
        assertFalse(stopDeletable(2))
        assertTrue(stopDeletable(3))
        // the bar's top at 764 (the card from 658): the menu 254 x 66 at y 682-748
        val (x100, y) = stopMenuOrigin(100.dp, 764.dp, 390.dp)
        assertEquals(12f, x100.value, 0.01f)
        assertEquals(682f, y.value, 0.01f)
        assertEquals(66f, glassMenuHeight(listOf(1)).value, 0.01f)
        assertEquals(12f, stopMenuOrigin(50.dp, 764.dp, 390.dp).first.value, 0.01f)
        // a stop at 265: x 124-378, kept 12 from the right
        assertEquals(124f, stopMenuOrigin(265.dp, 764.dp, 390.dp).first.value, 0.01f)
        // the editor's hold: any move cancels it (a vertical drag deletes nothing), the drag follows x only
        val adjust = File("$dir/PocketAdjust.kt").readText()
        assertTrue(adjust.contains("if ((ev.position - down.position).getDistance() > slop) break"))
        assertTrue(adjust.contains("stopPosition(from + (ev.position.x - down.position.x).toDp(), width)"))
        assertTrue(adjust.contains("stopDeletable(g0.stops.size)"))
    }

    @Test
    fun theBarRunsFlatBeyondItsOutermostStops() {
        // a stop left alone at 0.5 by the left end's delete: its colour runs flat to the bar's left end
        val g = GradientInfo("Gradient", listOf(GradientStop(1f, 0xFFFFFFu), GradientStop(0.5f, 0x818185u)))
        assertEquals(listOf(0.5f to 0x818185, 1f to 0xFFFFFF), gradientColourStops(g))
        // drawn from the end stops' middles, so each stop sits on its own colour
        assertTrue(File("$dir/PocketAdjust.kt").readText().contains("gradientBrush(g, s.StopEnd.toPx(), size.width - s.StopEnd.toPx())"))
    }

    @Test
    fun aStopsColoursPopoverPointsAtTheStop() {
        // the library card's top at 657: the popover 0-260, its foot at 741, the arrow's tip at 756.5
        val top = 844f - AdjustSize.LibraryBottom.value - AdjustSize.LibraryHeight.value
        assertEquals(741f, top - AdjustSize.PopAbove.value + AdjustSize.PopHeight.value, 0.01f)
        assertEquals(756.5f, top - AdjustSize.PopAbove.value + AdjustSize.PopHeight.value + AdjustSize.ArrowHeight.value, 0.01f)
        assertEquals(32f, AdjustSize.ArrowWidth.value, 0f)
        // its tip over the stop (stop 99.7: tip ~101.5), kept off the popover's corners
        assertEquals(99.7f, popArrowX(99.7.dp).value, 0.01f)
        assertTrue(popArrowX(5.dp).value >= AdjustSize.PopCorner.value)
        assertTrue(popArrowX(400.dp).value <= AdjustSize.PopWidth.value - AdjustSize.PopCorner.value)
    }

    @Test
    fun renamingAGradientLiftsTheCardOverTheKeyboard() {
        // card y 658-821.7 -> 350-513.7: its foot 22.6 over the keyboard's top (536.3 on 844)
        val rest = 844.dp - AdjustSize.LibraryBottom - AdjustSize.LibraryHeight
        val risen = gradientCardTop(rest, 844.dp, (844f - 536.3f).dp)
        assertEquals(513.7f, (risen + AdjustSize.LibraryHeight).value, 0.01f)
        assertEquals(rest, gradientCardTop(rest, 844.dp, 0.dp))
        // "done" closes the keyboard, the name kept
        val adjust = File("$dir/PocketAdjust.kt").readText()
        assertTrue(adjust.contains("keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { focus.clearFocus() })"))
    }

    @Test
    fun holdingAGradientCardOffersDeleteThenDuplicateOverIt() {
        // 254 x 96 at x 68-322, y 626-722 for the chosen card at x 132-258, from y 730
        val (x, y) = gradientCardMenuOrigin(195.dp, 730.dp, 390.dp)
        assertEquals(68f, x.value, 0.01f)
        assertEquals(626f, y.value, 0.01f)
        assertEquals(96f, glassMenuHeight(listOf(2)).value, 0.01f)
        var did = ""
        val menu = gradientCardMenu(5, delete = { did += "d" }, duplicate = { did += "u" })
        assertEquals(listOf(listOf("Delete", "Duplicate")), menu.map { s -> s.map { it.label } })
        assertTrue(menu[0][0].danger)
        assertFalse(menu[0][1].danger)
        menu.flatten().forEach { it.act() }
        assertEquals("du", did)
        // the library keeps one: no Delete on the last
        assertEquals(listOf("Duplicate"), gradientCardMenu(1, {}, {}).flatten().map { it.label })
        // the next card takes a deleted chosen one's place; the chosen one stays chosen otherwise
        assertEquals(2, chosenAfterDelete(2, 2, 5))
        assertEquals(1, chosenAfterDelete(2, 1, 5))
        assertEquals(3, chosenAfterDelete(4, 4, 5))
        assertEquals(3, chosenAfterDuplicate(2, 1))
        assertEquals(2, chosenAfterDuplicate(2, 2))
    }

    @Test
    fun aPalettesNameIsRenamedByTappingItWithTheSheetFullHeight() {
        assertEquals(Detent.Full, palettesDetent(renaming = true, tall = false))
        assertEquals(Detent.Small, palettesDetent(renaming = false, tall = false))
        assertEquals(Detent.Half, palettesDetent(renaming = false, tall = true))
        // full: the grabber 42 down under a 47-pt safe area
        assertEquals(42f, sheetTop(Detent.Full, 844.dp, 47.dp).value, 0.01f)
        val palettes = File("$dir/PocketPalettes.kt").readText()
        // no Rename in the "…" menu; the name typed afresh over a dim placeholder, capitals for a sentence
        assertFalse(palettes.substringAfter("private fun paletteMenu(").substringBefore("\n}\n").contains("Rename"))
        assertTrue(palettes.contains("KeyboardCapitalization.Sentences"))
        assertEquals(argb(0xFF353536), PaletteDark.Placeholder.toArgb())
    }

    @Test
    fun theDarkPalettesCardsAndAlertTakeTheirReadings() {
        assertEquals(argb(0xFF4C4C4C), PaletteDark.CardsCard.toArgb())
        assertEquals(argb(0xFFC4C4C4), PaletteDark.Name.toArgb())
        assertEquals(argb(0xFF0090FD), PaletteDark.Check.toArgb())
        assertEquals(argb(0xFFA9A9A9), PaletteDark.Dots.toArgb())
        assertEquals(argb(0xFFC4C4C4), PaletteDark.ModesInk.toArgb())
        // the track #474747-#4E4E4D
        assertTrue(PaletteDark.Modes.toArgb() and 0xFF in 0x47..0x4E)
        // Delete Palette, dark
        assertEquals(argb(0xFF222222), AlertDark.Card.toArgb())
        assertTrue(AlertDark.Rim.toArgb() and 0xFF in 0x47..0x53)
        assertEquals(argb(0xFFC4C4C4), AlertDark.Ink.toArgb())
        assertTrue(AlertDark.Cancel.toArgb() and 0xFF in 0x25..0x28)
        assertEquals(argb(0xFFFFFFFF), AlertDark.CancelInk.toArgb())
        assertEquals(argb(0xFFFE2D2E), AlertDark.Danger.toArgb())
        // a white canvas dimmed to #4B4B4A, the #252525 surround to #0B0B0B
        val a = AlertDark.Dim.alpha
        assertEquals(0x4B.toFloat(), 255 * (1 - a), 1.5f)
        assertEquals(0x0B.toFloat(), 0x25 * (1 - a), 1.5f)
    }

    @Test
    fun theOnionSwatchesTintBeforeAndAfterAndTakeARimInDark() {
        // left = the frames before, right = the frames after (the right turned frame 3 red)
        val anim = File("$dir/PocketAnimation.kt").readText()
        assertTrue(anim.contains("if (target == 0) it.copy(before = colour) else it.copy(after = colour)"))
        assertTrue(anim.contains("for ((i, rgb) in listOf(before, after).withIndex())"))
        assertEquals(argb(0xFF959695), OnionDark.SwatchRim.toArgb())
        assertTrue(OnionDark.SwatchRimWidth.value in 0.7f..1f)
        assertEquals(argb(0xFF6C6D73), OnionDark.Grabber.toArgb())
        assertEquals(argb(0xFFC0C0C0), OnionDark.Reset.toArgb())
        assertEquals(argb(0xFF393939), OnionDark.TabChosen.toArgb())
        assertEquals(argb(0xFFC3C3C3), OnionDark.TabGlyph.toArgb())
        // the dark Settings pulled up
        assertEquals(argb(0xFF1F1F20), SettingsDark.Sheet.toArgb())
        assertEquals(2.7f, SettingsDark.Fill.value, 0f)
        assertEquals(11.7f, SettingsDark.ThumbWidth.value, 0f)
        assertEquals(10f, SettingsDark.ThumbHeight.value, 0f)
    }

    @Test
    fun theDarkSwipedBrushRowAndTheDarkBarsTakeTheirReadings() {
        assertEquals(argb(0xFF494948), BrushSwipe.GreyDark.toArgb())
        assertEquals(argb(0xFFC4C4C4), BrushSwipe.InkDark.toArgb())
        assertEquals(argb(0xFFFE3946), BrushSwipe.Red.toArgb())
        // Clone's bar, dark (as QuickShape's)
        assertEquals(argb(0xFF262626), AdjustBarDark.Fill.toArgb())
        assertEquals(argb(0xFF3B3B3B), AdjustBarDark.Rim.toArgb())
        assertEquals(argb(0xFFF3F3F3), AdjustBarDark.Title.toArgb())
        assertEquals(argb(0xFFBDBDBD), AdjustBarDark.Subtitle.toArgb())
        assertEquals(argb(0xFF212121), AdjustBarDark.Done.toArgb())
        assertEquals(argb(0xFFF3F3F3), AdjustBarDark.Tick.toArgb())
        // the side bar's Pressure card, dark: the Size card's glass, #666666 over the white canvas, white words
        val card = SliderCardDark.Card
        assertEquals(0x66.toFloat(), (card.red * card.alpha + (1 - card.alpha)) * 255f, 1.5f)
        assertEquals(argb(0xFFFFFFFF), SliderCardDark.Ink.toArgb())
    }

    @Test
    fun theBrushCursorIsTheBrushsOwnOutlineInAThinLineDrawnByTheCanvas() {
        assertEquals(1f, BrushCursorLine.Width.value, 0f)
        // a loop in brush diameters about the middle: 52 x 39 for a 52 diameter, as Night Heron at 51%
        val at = BrushCursorAt(100f, 200f, 26f)
        val loop = listOf(-0.5f, -0.375f, 0.5f, -0.375f, 0.5f, 0.375f, -0.5f, 0.375f)
        val laid = brushCursorLoops(at, listOf(loop)).single()
        assertEquals(listOf(Offset(74f, 180.5f), Offset(126f, 180.5f), Offset(126f, 219.5f), Offset(74f, 219.5f)), laid)
        // the round tip (no outline traced): a circle of the stamp's radius
        val circle = brushCursorLoops(at, emptyList()).single()
        assertTrue(circle.all { kotlin.math.abs(kotlin.math.hypot(it.x - 100f, it.y - 200f) - 26f) < 0.01f })
        // sent to the shared core as x, y pairs (window pixels), which draws it over the canvas with
        // each pixel 1 - v² of the paint under it (white over black); nothing sent while none shows
        assertEquals(listOf(listOf(74f, 180.5f, 126f, 180.5f, 126f, 219.5f, 74f, 219.5f)), brushCursorOutline(at, listOf(loop)))
        assertEquals(emptyList<List<Float>>(), brushCursorOutline(null, listOf(loop)))
        // traced once as a stroke begins, gone on lift
        val vm = File("$dir/PocketViewModel.kt").readText()
        assertTrue(vm.contains("if (now != null && cursor == null) cursorShape = runCatching { session?.brushOutline() }.getOrNull().orEmpty()"))
        assertTrue(vm.contains("session?.setCursorOutline(outline, BrushCursorLine.Width.value * density)"))
        // no longer drawn by the interface over the canvas's surface (which it can't read)
        val screen = File("$dir/PocketCanvasScreen.kt").readText()
        assertFalse(screen.contains("BrushCursorRing"))
        assertTrue(screen.contains("vm.showCursor(x, y, r, v.resources.displayMetrics.density)"))
    }

    @Test
    fun quickMenusSevenCapsulesStandAsAHexagonAtTheScreensMiddle() {
        assertEquals(100f, QuickMenuSize.Button.value, 0f)
        assertEquals(52f, QuickMenuSize.ButtonHeight.value, 0f)
        // centred on (195, 422): the top's ax 145,335, upper right 254,365, lower right 254,427,
        // bottom 145,457, lower left 36,427, upper left 36,365 (each 100 x 52)
        val corners = listOf(145f to 335f, 254f to 365f, 254f to 427f, 145f to 457f, 36f to 427f, 36f to 365f)
        for ((i, c) in corners.withIndex()) {
            val (dx, dy) = quickMenuSlot(i)
            assertEquals("slot $i x", c.first, 195f + dx.value - 50f, 0.01f)
            assertEquals("slot $i y", c.second, 422f + dy.value - 26f, 0.6f)
        }
        // the light middle and the grey glass buttons: #7A7B7A over white
        assertEquals(argb(0xFF0F0F0F), QuickMenuSize.MiddleInk.toArgb())
        val b = QuickMenuSize.ButtonFill
        val overWhite = (b.red * b.alpha + (1 - b.alpha)) * 255f
        assertEquals(0x7A.toFloat(), overWhite, 1.5f)
        assertEquals(argb(0xFFF6F6F6), QuickMenuSize.ButtonInk.toArgb())
        // the list card: 240 wide, its menu in use a blue row 224 x 48 (the header read #3B3B3B in capture 11)
        assertEquals(240f, QuickMenuSize.ListWidth.value, 0f)
        assertEquals(224f, (QuickMenuSize.ListWidth - QuickMenuSize.RowX * 2).value, 0f)
        assertEquals(argb(0xFF3B3B3B), QuickMenuSize.Header.toArgb())
        assertEquals(argb(0xFFC6C6C6), QuickMenuSize.Title.toArgb())
    }

    @Test
    fun aFingersDoubleTapOpensQuickMenuAndOnlyThat() {
        val t = DoubleTaps()
        // two quick taps close together: the second's lift
        t.down(100f, 100f, 0L, true)
        assertFalse(t.up(80L, 50f))
        t.down(110f, 104f, 200L, true)
        assertTrue(t.up(260L, 50f))
        // a third tap starts afresh
        t.down(110f, 104f, 400L, true)
        assertFalse(t.up(450L, 50f))
        // too slow between them
        val slow = DoubleTaps()
        slow.down(0f, 0f, 0L, true); slow.up(50L, 50f)
        slow.down(0f, 0f, 500L, true)
        assertFalse(slow.up(550L, 50f))
        // a pen, a moved finger, or a second finger is no tap
        val pen = DoubleTaps()
        pen.down(0f, 0f, 0L, false); pen.up(50L, 50f); pen.down(0f, 0f, 100L, false)
        assertFalse(pen.up(150L, 50f))
        val moved = DoubleTaps()
        moved.down(0f, 0f, 0L, true); moved.up(50L, 50f); moved.down(0f, 0f, 100L, true); moved.move(40f, 0f, 10f)
        assertFalse(moved.up(150L, 50f))
        val two = DoubleTaps()
        two.down(0f, 0f, 0L, true); two.up(50L, 50f); two.down(0f, 0f, 100L, true); two.join()
        assertFalse(two.up(150L, 50f))
        // far apart
        val far = DoubleTaps()
        far.down(0f, 0f, 0L, true); far.up(50L, 50f); far.down(200f, 0f, 100L, true)
        assertFalse(far.up(150L, 50f))
        // the second tap's stroke is taken back, not ended; QuickMenu's switch is a real one now
        assertTrue(File("$dir/PocketCanvasView.kt").readText().contains("quick -> s.touchCancelOne(e.getPointerId(i).toULong()).also { post { onDoubleTap() } }"))
        assertTrue(File("$dir/PocketTools.kt").readText().contains("ActionRow.Switch(\"QuickMenu\", vm.quickMenu) { vm.changeQuickMenu(it) }"))
    }

    @Test
    fun anOpenStacksNameGoesBackLikeItsChevron() {
        val gallery = File("$dir/PocketGalleryScreen.kt").readText()
        val title = gallery.substringAfter("private fun StackTitle(").substringBefore("\n}\n")
        assertEquals(2, Regex("""clickable\(onClickLabel = "Back", onClick = back\)""").findAll(title).count())
    }
}
