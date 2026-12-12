package io.github.artcraftandroid.procraft.canvas

import java.io.ByteArrayInputStream
import java.io.InputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PluginFilePicksTest {
    private data class Answer(val plugin: String, val request: ULong, val picked: String?)

    private val answers = mutableListOf<Answer>()
    private val opened = mutableListOf<List<String>>()
    private val picks = PluginFilePicks<String> { plugin, request, picked -> answers += Answer(plugin, request, picked) }

    private fun pickerOpens() {
        picks.opener = { types -> opened += types.toList(); true }
    }

    @Test
    fun aPluginsAskReachesTheAppsPickerThroughThePlatform() {
        val asked = mutableListOf<Triple<String, ULong, List<String>>>()
        val platform = AndroidPluginPlatform(
            wakeUp = {},
            askFolder = { _, _ -> false },
            askFile = { plugin, request, accept -> asked += Triple(plugin, request, accept); true },
        )
        assertTrue("the picker is shown: the core answers the plugin { request }, not unsupported", platform.pickFile("jane.qr", 7u, listOf("image/png")))
        assertEquals(listOf(Triple("jane.qr", 7uL, listOf("image/png"))), asked)
        assertFalse(AndroidPluginPlatform({}, { _, _ -> true }, { _, _, _ -> false }).pickFile("jane.qr", 8u, emptyList()))
    }

    @Test
    fun theFilePickedGoesBackToTheAskOnce() {
        pickerOpens()
        picks.ask("jane.qr", 7u, listOf("image/png", "image/jpeg"))
        assertEquals(listOf(listOf("image/png", "image/jpeg")), opened)
        assertTrue(picks.showing)
        assertTrue("nothing told before the picker answers", answers.isEmpty())

        picks.picked("content://docs/photo.png")
        assertEquals(listOf(Answer("jane.qr", 7u, "content://docs/photo.png")), answers)
        assertFalse(picks.showing)

        // a second answer (a stray result) reaches no one
        picks.picked("content://docs/other.png")
        picks.picked(null)
        assertEquals(1, answers.size)
    }

    @Test
    fun aCancelledPickerAnswersTheAskWithNothing() {
        pickerOpens()
        picks.ask("jane.qr", 3u, emptyList())
        assertEquals(listOf(listOf("*/*")), opened)
        picks.picked(null)
        assertEquals(listOf(Answer("jane.qr", 3u, null)), answers)
        assertFalse(picks.showing)
    }

    @Test
    fun anAskWhileThePickerShowsIsAnsweredAsCancelledAndTheFirstStillGetsItsFile() {
        pickerOpens()
        picks.ask("jane.qr", 1u, listOf("image/png"))
        picks.ask("sam.notes", 9u, listOf("text/plain"))
        assertEquals("one picker at a time", 1, opened.size)
        assertEquals(listOf(Answer("sam.notes", 9u, null)), answers)

        picks.picked("content://docs/a.png")
        assertEquals(Answer("jane.qr", 1u, "content://docs/a.png"), answers.last())
        assertEquals(2, answers.size)

        // and the next ask opens it again
        picks.ask("sam.notes", 10u, listOf("text/plain"))
        assertEquals(2, opened.size)
        assertTrue(picks.showing)
    }

    @Test
    fun withNoPickerToShowTheAskIsAnsweredAtOnceAndNothingSticks() {
        // no activity
        picks.ask("jane.qr", 1u, emptyList())
        assertEquals(listOf(Answer("jane.qr", 1u, null)), answers)
        assertFalse(picks.showing)

        // the picker didn't open
        picks.opener = { false }
        picks.ask("jane.qr", 2u, emptyList())
        assertEquals(Answer("jane.qr", 2u, null), answers.last())
        assertFalse(picks.showing)

        // opening it failed outright
        picks.opener = { throw IllegalStateException("no activity to handle it") }
        picks.ask("jane.qr", 3u, emptyList())
        assertEquals(Answer("jane.qr", 3u, null), answers.last())
        assertFalse(picks.showing)

        // and a picker that opens later still works
        pickerOpens()
        picks.ask("jane.qr", 4u, emptyList())
        picks.picked("content://docs/b.png")
        assertEquals(Answer("jane.qr", 4u, "content://docs/b.png"), answers.last())
        assertEquals(4, answers.size)
    }

    @Test
    fun thePickerTakesThePluginsMimeTypesAndOtherwiseAnyFile() {
        fun types(vararg accept: String) = PluginFilePicks.types(accept.toList()).toList()
        assertEquals(listOf("*/*"), types())
        assertEquals(listOf("image/png", "image/jpeg"), types("image/png", "image/jpeg"))
        assertEquals("cleaned and once each", listOf("image/png", "image/*"), types(" Image/PNG ", "image/png", "image/*"))
        assertEquals(listOf("application/vnd.api+json"), types("application/vnd.api+json"))
        assertEquals("only names it can't take: any file", listOf("*/*"), types("png", ".jpg", "", "image/", "/png", "image/png;q=1"))
        assertEquals("the ones it can take kept", listOf("text/plain"), types("txt", "text/plain"))
        assertEquals("any among them: any", listOf("*/*"), types("image/png", "*/*"))
    }

    @Test
    fun aPickedFileIsReadWholeUpToTheMostAPluginCanReadBack() {
        assertEquals("the core's MOST_FILE (plugin_api.rs): what files.read hands back", 32 * 1024 * 1024, PluginFilePicks.MOST_BYTES)

        val bytes = ByteArray(200_000) { (it % 251).toByte() }
        assertArrayEquals(bytes, PluginFilePicks.readUpTo(ByteArrayInputStream(bytes), most = 200_000))
        assertArrayEquals(bytes, PluginFilePicks.readUpTo(Trickle(bytes), most = 200_000))
        assertNull("one byte over", PluginFilePicks.readUpTo(ByteArrayInputStream(bytes), most = 199_999))
        assertNull(PluginFilePicks.readUpTo(Trickle(bytes), most = 199_999))
        assertArrayEquals(ByteArray(0), PluginFilePicks.readUpTo(ByteArrayInputStream(ByteArray(0))))

        // the real bound: a 32 MB file read whole, one byte more not at all (and not read on past it)
        val most = PluginFilePicks.MOST_BYTES.toLong()
        val start = System.nanoTime()
        val whole = PluginFilePicks.readUpTo(Zeros(most))
        val ms = (System.nanoTime() - start) / 1_000_000
        assertEquals(PluginFilePicks.MOST_BYTES, whole?.size)
        val over = Zeros(most * 4)
        assertNull(PluginFilePicks.readUpTo(over))
        assertTrue("stopped at the bound, read ${over.given}", over.given <= most + 64 * 1024)
        println("PluginFilePicks: a 32 MB picked file read in $ms ms")
        assertTrue("a 32 MB file read in $ms ms (bound 3000)", ms < 3000)
    }

    @Test
    fun aPickedFileIsToldByTheNameItsProviderShows() {
        assertEquals("my photo.png", PluginFilePicks.shownName("my photo.png"))
        assertEquals("photo.png", PluginFilePicks.shownName("  photo.png "))
        assertEquals("file", PluginFilePicks.shownName(null))
        assertEquals("file", PluginFilePicks.shownName("   "))
        assertEquals("file", PluginFilePicks.shownName("a\u0000b.png"))
    }

    /** A stream that gives a few bytes a read, as a slow provider does. */
    private class Trickle(private val bytes: ByteArray) : InputStream() {
        private var at = 0
        override fun read(): Int = if (at < bytes.size) bytes[at++].toInt() and 0xff else -1
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (at >= bytes.size) return -1
            val n = minOf(len, 7, bytes.size - at)
            System.arraycopy(bytes, at, b, off, n)
            at += n
            return n
        }
    }

    /** [size] zero bytes, counting how many it gave. */
    private class Zeros(private val size: Long) : InputStream() {
        var given = 0L
        override fun read(): Int = if (given < size) { given++; 0 } else -1
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (given >= size) return -1
            val n = minOf(len.toLong(), size - given).toInt()
            b.fill(0, off, off + n)
            given += n
            return n
        }
    }
}
