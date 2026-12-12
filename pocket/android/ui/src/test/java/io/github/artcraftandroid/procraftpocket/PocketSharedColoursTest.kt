package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.canvas.keptOfSecond
import io.github.artcraftandroid.procraft.canvas.secondRgbOf
import io.github.artcraftandroid.procraft.ui.hsvToRgb
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** The colours both interfaces keep in one store: what a canvas opens on, and what is kept back. */
class PocketSharedColoursTest {
    @Test
    fun a_canvas_opens_on_the_colour_the_full_interface_kept() {
        // the full interface's first colour (hue 0.59, full saturation and brightness)
        assertEquals(hsvToRgb(0.59f, 1f, 1f), openingRgb(listOf(0.59f, 1f, 1f)))
        // an orange chosen there
        assertEquals(0xF26C0C, openingRgb(listOf(25f / 360f, 0.95f, 0.95f)))
        // something that isn't three numbers: the first colour
        assertEquals(FIRST_BRUSH_RGB, openingRgb(emptyList()))
        assertEquals(FIRST_BRUSH_RGB, openingRgb(listOf(Float.NaN, 1f, 1f)))
    }

    @Test
    fun an_unchanged_colour_is_not_kept_back_so_a_grey_keeps_its_hue() {
        // a grey chosen on a red hue in the full interface: as RGB its hue is gone
        val kept = listOf(0.0f, 0f, 0.5f)
        val given = openingRgb(kept)
        assertNull("opened and left alone: the store keeps the hue it was chosen on", brushColourToKeep(given, given))
        // a colour changed on the phone's interface: kept as hue, saturation and brightness
        val green = 0x00FF00
        val hsv = assertNotNullAnd(brushColourToKeep(green, given))
        assertEquals(1f / 3f, hsv[0], 1e-4f)
        assertEquals(1f, hsv[1], 1e-6f)
        assertEquals(1f, hsv[2], 1e-6f)
        assertEquals(green, openingRgb(hsv))
    }

    @Test
    fun the_second_colour_round_trips_through_the_store() {
        for (rgb in listOf(0xFFFFFF, 0x000000, 0x123456, 0x80FF7F)) assertEquals(rgb, secondRgbOf(keptOfSecond(rgb)))
    }

    private fun assertNotNullAnd(v: List<Float>?): List<Float> {
        assertNotNull(v)
        return v!!
    }
}
