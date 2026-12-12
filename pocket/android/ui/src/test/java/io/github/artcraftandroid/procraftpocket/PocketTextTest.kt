package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.TextTypeface
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The Add text editor: its Edit style sheet as measured (390 pt) and on the S25 (525 dp), its ranges and its menu. */
class PocketTextTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 1f) = assertEquals(what, want, got.value, within)

    @Test
    fun theStyleSheetStandsWhereMeasured() {
        // half screen: 8 in, its drawn edge at 525.5 and its foot 8 above the screen's (shots 64, 64b;
        // the shadow above it and the grabber's button at 520 reach higher)
        val half = textSheetFrame(390.dp, 844.dp, 0.dp, tall = false)
        near("x", 8f, half.x, 0.01f)
        near("width", 374f, half.width, 0.01f)
        near("top", 525.5f, half.top)
        near("foot", 836f, half.top + half.height, 0.5f)
        // pulled up: its edge at 314.3 (shot 64c), the grabber's button at 309
        val full = textSheetFrame(390.dp, 844.dp, 0.dp, tall = true)
        near("full top", 314.3f, full.top)
        // the grabber's bar 4.5 under the edge (530 on the phone)
        near("grabber", 530f, half.top + TextSheetSize.GrabberTop)
        // the top row, the segments and the content under them
        val s = TextSheetSize
        near("buttons", 540f, half.top + s.ButtonTop)
        near("buttons full", 329f, full.top + s.ButtonTop)
        near("segments", 605f, half.top + s.SegmentTop)
        near("segments full", 394f, full.top + s.SegmentTop)
        near("lists", 644f, half.top + s.ContentTop)
        near("design card", 433f, full.top + s.ContentTop)
        // Cancel at the left; Show Keyboard, Import and Done at the right, 43 across
        val xs = textSheetButtons(half.width).map { half.x + it }
        listOf(23f, 217f, 270f, 324f).zip(xs).forEach { (want, got) -> near("button", want, got, 0.5f) }
        near("segments' width", 344f, half.width - s.Margin * 2, 0.5f)
    }

    @Test
    fun onTheS25TheSheetTakesTheWidthAndStandsOnTheButtons() {
        // 525 dp across, 1138 tall, a 48-dp bar of buttons at its foot
        val half = textSheetFrame(525.dp, 1138.dp, 48.dp, tall = false)
        near("width", 509f, half.width, 0.01f)
        near("foot", 1082f, half.top + half.height, 0.01f)
        near("tall", 311f, half.height, 0.01f)
        near("full tall", 522f, textSheetFrame(525.dp, 1138.dp, 48.dp, tall = true).height, 0.01f)
        // the buttons at the right keep their place from the right edge
        val xs = textSheetButtons(half.width).map { half.x + it }
        listOf(23f, 352f, 405f, 459f).zip(xs).forEach { (want, got) -> near("button", want, got, 0.5f) }
        // never above the status bar on a short screen
        assertEquals(40.dp, textSheetFrame(390.dp, 500.dp, 0.dp, tall = true, safeTop = 40.dp).top)
    }

    @Test
    fun theTypefaceListsAndTheTogglesTakeWhatTheWidthGives() {
        // fonts x 23-237, styles 237-367 (shot 64)
        val (fonts, styles) = typefaceListWidths(374.dp)
        near("fonts", 214f, fonts, 0.01f)
        near("styles", 130f, styles, 0.01f)
        val (wideFonts, wideStyles) = typefaceListWidths(509.dp)
        near("fonts on the S25", 349f, wideFonts, 0.01f)
        near("styles on the S25", 130f, wideStyles, 0.01f)
        // Underline, Text Outline and vertical: 103, 102 and 103 wide, 7 apart (shot 64f)
        near("toggle", 102.7f, textToggleWidth(374.dp), 0.4f)
        near("toggle on the S25", 147.7f, textToggleWidth(509.dp), 0.4f)
        // rows 40.4 apart, the chosen typeface a 28-tall pill
        near("row", 40.4f, TextSheetSize.ListRow, 0.01f)
        near("pill", 28f, TextSheetSize.ListPill, 0.01f)
    }

    @Test
    fun theDesignRowsAndTheirThumbsStandWhereMeasured() {
        val s = TextSheetSize
        val card = 433f
        // Size's row at 444 and Opacity's at 722, 55.6 apart; Size's bar at 481
        near("first row", 444f, (card.dp + s.DesignFirstRow), 0.6f)
        near("last row", 722f, card.dp + s.DesignFirstRow + s.DesignPitch * 5, 0.6f)
        near("bar", 481f, card.dp + s.DesignFirstRow + s.DesignTrackY, 0.6f)
        // the thumb's middle runs 60.5 to 329.2 on the card from 23 to 367
        near("thumb least", 60.5f, 23.dp + s.DesignTrackX + s.DesignThumbInset, 0.6f)
        near("thumb most", 329.2f, 367.dp - s.DesignTrackRight - s.DesignThumbInset, 0.6f)
    }

    @Test
    fun sizeRunsFromOnePointToAThousandPixelsAlongTheMeasuredCurve() {
        val r = TextRanges
        val dpi = 132f
        val pt = { px: Float -> px * 72f / dpi }
        assertEquals("1pt", pointsText(pt(r.sizeAt(0f, dpi))))
        // the top: a thousand pixels to the whole point, read "545pt" as measured (not 545.5)
        assertEquals("545pt", pointsText(pt(r.sizeAt(1f, dpi))))
        assertEquals(1000f, r.sizeAt(1f, dpi), 1f)
        assertEquals(1000f, r.sizeAt(1f, 72f), 0.01f)
        assertEquals("1000pt", pointsText(r.sizeAt(1f, 72f)))
        assertEquals(1000f, r.sizeMost(Float.NaN), 0f)
        assertEquals(1000f, r.sizeMost(0f), 0f)
        // the default 183.3 pt stood 0.6085 of the way along (shot 64c)
        assertEquals(183.3f, pt(r.sizeAt(0.6085f, dpi)), 0.5f)
        assertEquals(0.6085f, r.sizePlace(183.3f * dpi / 72f, dpi), 0.002f)
        // there and back, kept on the slider
        for (v in listOf(0f, 0.1f, 0.5f, 0.9f, 1f)) assertEquals(v, r.sizePlace(r.sizeAt(v, dpi), dpi), 1e-4f)
        assertEquals(0f, r.sizePlace(Float.NaN, dpi))
        assertEquals(1f, r.sizePlace(5000f, dpi))
        // Kerning and Tracking to ±500% (shot 64e: "-500.0%")
        assertEquals("-500.0%", percentOne(r.bothAt(0f, r.SPACING_MOST)))
        assertEquals("500.0%", percentOne(r.bothAt(1f, r.SPACING_MOST)))
        // Leading and Baseline to ±500 pixels in whole points: "-273pt" on a 132-dpi canvas
        val off = r.offsetMost(dpi)
        assertEquals("-273pt", wholePointsText(pt(r.bothAt(0f, off))))
        assertEquals("273pt", wholePointsText(pt(r.bothAt(1f, off))))
        assertEquals(500f, off, 1f)
        assertEquals(500f, r.offsetMost(Float.NaN), 0f)
        // kept in sizes: at a 1-point size that is 273 sizes, at 1000 pixels half of one
        assertEquals(273f, r.offsetInSizes(off, 132f / 72f), 0.5f)
        assertEquals(0.5f, r.offsetInSizes(500f, 1000f), 1e-6f)
        assertEquals(0f, r.offsetInSizes(500f, 0f), 0f)
        assertEquals(0f, r.offsetInSizes(Float.NaN, 10f), 0f)
        // the two-way sliders: their middle is 0
        assertEquals(0f, r.bothAt(0.5f, 1f), 1e-6f)
        assertEquals(-1f, r.bothAt(0f, 1f), 1e-6f)
        assertEquals(0.75f, r.bothPlace(0.5f, 1f), 1e-6f)
        assertEquals(0.5f, r.bothPlace(Float.NaN, 1f))
    }

    @Test
    fun theValuesReadAsMeasured() {
        assertEquals("183.3pt", pointsText(183.3f))
        assertEquals("1pt", pointsText(1f))
        assertEquals("545pt", pointsText(545.02f))
        assertEquals("0pt", pointsText(Float.NaN))
        assertEquals("0.0%", percentOne(0f))
        assertEquals("100.0%", percentOne(1f))
        assertEquals("-100.0%", percentOne(-1f))
        assertEquals("0pt", wholePointsText(0f))
        assertEquals("-273pt", wholePointsText(-272.7f))
        assertEquals("0pt", wholePointsText(Float.POSITIVE_INFINITY))
    }

    @Test
    fun theChosenLettersHandlesAreShortBarsWithTheirDotsOutsideTheLine() {
        // a line 48 tall from y 264 (shot 63): the first end's bar 264-273, its dot at 259.2; the
        // last end's bar 303-312, its dot at 316.8
        val (a0, a1, aDot) = handleAt(Offset(156f, 264f), Offset(156f, 312f), true, 9f, 4.8f)
        assertEquals(Offset(156f, 264f), a0)
        assertEquals(273f, a1.y, 1e-4f)
        assertEquals(259.2f, aDot.y, 1e-4f)
        val (b0, b1, bDot) = handleAt(Offset(207f, 264f), Offset(207f, 312f), false, 9f, 4.8f)
        assertEquals(303f, b0.y, 1e-4f)
        assertEquals(Offset(207f, 312f), b1)
        assertEquals(316.8f, bDot.y, 1e-4f)
        // a line shorter than the bar: the bar is the line
        val (s0, s1, _) = handleAt(Offset(0f, 0f), Offset(0f, 5f), true, 9f, 4.8f)
        assertEquals(5f, (s1 - s0).getDistance(), 1e-4f)
        // turned with the view: along the line, whichever way it points
        val (_, t1, tDot) = handleAt(Offset(0f, 0f), Offset(20f, 0f), true, 9f, 4.8f)
        assertEquals(Offset(9f, 0f), t1)
        assertEquals(Offset(-4.8f, 0f), tDot)
        // no line at all: the dot above, nothing drawn long
        val (z0, z1, zDot) = handleAt(Offset(3f, 3f), Offset(3f, 3f), true, 9f, 4.8f)
        assertEquals(z0, z1)
        assertEquals(3f, zDot.x, 1e-4f)
        assertEquals(-1.8f, zDot.y, 1e-4f)
        assertEquals(9f, TextHandleSize.Bar.value, 0f)
    }

    @Test
    fun theEditMenuSitsOverTheText() {
        // Edit style | Cut | Copy | Paste and the forward disc: 332 wide, 44 tall (shot 63b: x 32-364, y 213)
        assertEquals(listOf("Edit style", "Cut", "Copy", "Paste"), TEXT_MENU_ITEMS)
        near("width", 332f, textMenuWidth(), 0.5f)
        val box = Rect(20f, 263f, 370f, 300f)
        val (x, y) = textMenuOrigin(box, 390.dp, 47.dp)
        near("x", 29f, x, 0.5f)
        near("y", 213f, y, 0.5f)
        // no room above: below the box; kept on a narrow screen
        val (_, below) = textMenuOrigin(Rect(20f, 60f, 370f, 100f), 390.dp, 47.dp)
        near("below", 106f, below, 0.5f)
        val (left, _) = textMenuOrigin(Rect(0f, 263f, 40f, 300f), 390.dp, 47.dp)
        near("kept in", 8f, left, 0.01f)
        val (right, _) = textMenuOrigin(Rect(480f, 263f, 520f, 300f), 525.dp, 47.dp)
        near("kept in at the right", 525f - 8f - 332f, right, 0.5f)
    }

    @Test
    fun tapsChooseAndTheMenuFollows() {
        // two or three taps show the menu; one at the caret toggles it, elsewhere it goes
        assertTrue(menuAfterTap(2, samePlace = false, shown = false))
        assertTrue(menuAfterTap(3, samePlace = true, shown = true))
        assertTrue(menuAfterTap(1, samePlace = true, shown = false))
        assertFalse(menuAfterTap(1, samePlace = true, shown = true))
        assertFalse(menuAfterTap(1, samePlace = false, shown = true))
        // taps in a row: near and quick count on, up to three
        val at = Offset(100f, 100f)
        assertEquals(2, tapsInRow(1, 1000L, at, 1200L, Offset(110f, 100f), 300L, 50f))
        assertEquals(3, tapsInRow(2, 1000L, at, 1200L, at, 300L, 50f))
        assertEquals(1, tapsInRow(3, 1000L, at, 1200L, at, 300L, 50f))
        assertEquals(1, tapsInRow(1, 1000L, at, 1400L, at, 300L, 50f))
        assertEquals(1, tapsInRow(1, 1000L, at, 1200L, Offset(300f, 100f), 300L, 50f))
    }

    @Test
    fun windowAndCanvasMapBothWays() {
        // a turned, zoomed and moved view
        val a = 0.6f
        val b = 0.8f
        val m = listOf(a * 2f, b * 2f, -b * 2f, a * 2f, 40f, -12f)
        for (p in listOf(Offset(0f, 0f), Offset(123f, 456f), Offset(-30f, 2048f))) {
            val w = canvasToWindow(p.x, p.y, m)
            val back = assertNotNullReturn(windowToCanvas(w.x, w.y, m))
            assertEquals(p.x, back.x, 1e-3f)
            assertEquals(p.y, back.y, 1e-3f)
        }
        assertNull(windowToCanvas(0f, 0f, listOf(0f, 0f, 0f, 0f, 0f, 0f)))
        assertNull(windowToCanvas(0f, 0f, emptyList()))
        // a box through an unturned view
        val r = windowBox(listOf(10f, 20f, 100f, 50f), listOf(2f, 0f, 0f, 2f, 5f, 5f))!!
        assertEquals(Rect(25f, 45f, 225f, 145f), r)
        assertNull(windowBox(listOf(1f), m))
    }

    private fun <T> assertNotNullReturn(v: T?): T {
        assertNotNull(v)
        return v!!
    }

    @Test
    fun theTextLayersMenuAndThePanelsWhileEditing() {
        // a text layer's options in the phone's order (dark-landscape-text: Edit Text between Clipping Mask and Rasterize)
        assertEquals(
            listOf("Rename", "Select", "Copy", "Mask", "Clipping Mask", "Edit Text", "Rasterize", "Reference", "Merge Down", "Combine Down"),
            TEXT_LAYER_OPTIONS,
        )
        // every option but the text's own is a layer's
        val layer = LAYER_OPTIONS.map { it.first }.toSet()
        assertTrue(TEXT_LAYER_OPTIONS.filter { it != "Edit Text" && it != "Rasterize" }.all { it in layer })
        // Colours stays beside text being edited; any other panel ends the edit, kept
        assertFalse(textEndsFor(Panel.Colours))
        for (p in Panel.entries.filter { it != Panel.Colours }) assertTrue("$p", textEndsFor(p))
        // the tablet's bundled face isn't on the phone's list
        val listed = pocketTypefaces(listOf(TextTypeface("Sans Serif", "sans-serif"), TextTypeface("Inter", "inter"), TextTypeface("Mine", "file:/x.ttf")))
        assertEquals(listOf("sans-serif", "file:/x.ttf"), listed.map { it.family })
    }

    @Test
    fun theHiddenFieldsCaretStaysInsideItAndTheImportGlyphIsAsMeasured() {
        // the S25 at 9:29: "Hello" typed, the 14 sp default's caret line (16.4) in a 1-dp field slid
        // the screen down 30 px (14.6 dp at 2.05625); the caret's line must fit inside the field
        assertTrue(HiddenFieldSize.LineMost <= HiddenFieldSize.Tall)
        // 1 sp at the largest font scale (2) and a 1.5 line still within that line
        assertTrue(HiddenFieldSize.Font.value * 2f * 1.5f <= HiddenFieldSize.LineMost.value)
        // Import's glyph: 17.0 x 21.9 ink at 60 on the S25 against 16 x 21 on the phone (64-style)
        near("import ink wide", 16f, TextSheetSize.ImportGlyph * (17.0f / 60f), 0.3f)
        near("import ink tall", 21f, TextSheetSize.ImportGlyph * (21.9f / 60f), 0.4f)
    }

    @Test
    fun anUndoWhileEditingKeepsTheEditToUndoItUnlessTheTextIsEmpty() {
        // kept and undone as a step: a text an undo took back to editing (unchanged, no step of its
        // own) leaves with the next undo and its own step goes, not edited again and again
        assertTrue(textUndoKeeps("Hello"))
        // left empty it just goes: new, it makes no step and the undo would take an older one
        assertFalse(textUndoKeeps(""))
        assertFalse(textUndoKeeps("  \n"))
        assertFalse(textUndoKeeps(null))
    }

    @Test
    fun addTextZoomsASquareCanvasOutAndStandsTheBoxJustAboveItsTop() {
        // the phone (390 x 844 points, 3 pixels a point): a 2048 square fitted 390 across zooms out
        // to 246.7 points, centred on the screen's middle: x 72-318.7, y 298.3-545 as measured
        val fitted = 390f
        val shown = fitted * TEXT_ZOOM_SHARE
        val (left, top) = (390f - shown) / 2f to 422f - shown / 2f
        println("canvas %.2f pt (%.1f%% of fitted) at (%.2f, %.2f)".format(shown, TEXT_ZOOM_SHARE * 100f, left, top))
        assertEquals(246.7f, shown, 0.001f)
        assertEquals(63.3f, TEXT_ZOOM_SHARE * 100f, 0.05f)
        assertEquals(72f, left, 0.5f)
        assertEquals(298.3f, top, 0.5f)
        // the view it settles to, window pixels: the box (404 canvas pixels tall, as measured y -290 to
        // 114) stands with its middle 10.6 points (88 canvas pixels) above the top
        val k = shown * 3f / 2048f
        val m = listOf(k, 0f, 0f, k, left * 3f, top * 3f)
        val boxTop = newTextAbove(m, 3f, 404f)!!
        println("box from y %.1f to %.1f canvas pixels, middle %.1f pt above the top".format(boxTop, boxTop + 404f, -(boxTop + 202f) * k / 3f))
        assertEquals(-290f, boxTop, 1f)
        assertEquals(114f, boxTop + 404f, 1f)
        assertEquals(NEW_TEXT_ABOVE, -(boxTop + 202f) * k / 3f, 0.001f)
        // on screen: its middle at 287.7 (measured y 263.3-312)
        assertEquals((263.3f + 312f) / 2f, top - NEW_TEXT_ABOVE, 0.5f)
        // a view that isn't one places nothing
        assertNull(newTextAbove(listOf(0f, 0f, 0f, 0f, 0f, 0f), 3f, 100f))
        assertNull(newTextAbove(emptyList(), 3f, 100f))
        // Add text zooms out, places the box by the view it settles to and keeps the zoom (no fit after)
        val vm = File("src/main/java/io/github/artcraftandroid/procraftpocket/PocketViewModel.kt").readText()
        val add = vm.substringAfter("fun addText()").substringBefore("fun editText(")
        assertTrue(add.contains("s.settleToFitShare(TEXT_ZOOM_SHARE)"))
        assertTrue(add.contains("newTextAbove(going, window.density, tall)"))
        assertTrue(add.indexOf("settleToFitShare") < add.indexOf("newTextPlaced"))
        assertFalse(add.contains("settleToFit()") || add.contains("fitView()"))
    }
}
