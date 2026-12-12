package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.canvas.PENDING_BRUSH_FOLDER
import io.github.artcraftandroid.procraft.canvas.keepPendingBrushFile
import io.github.artcraftandroid.procraft.canvas.takePendingBrushFile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Files opened with the app while this interface shows: each goes to what takes it in. */
class PocketOpenedFilesTest {
    private val zip = byteArrayOf('P'.code.toByte(), 'K'.code.toByte(), 3, 4)
    private val png = byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte())

    @Test
    fun brushes_palettes_and_plugins_are_told_apart_from_artworks() {
        // brushes and sets of ours, and other apps' brush files
        for (name in listOf("Inks.brushset", "Pencil.BRUSH", "Charcoal_KA.bundle", "tips.abr", "pipe.gih", "pen.kpp", "tool.sut")) {
            assertEquals(name, FileKind.Brushes, fileKind(name, zip))
        }
        // palettes: ours, and Adobe's by name or by their first bytes whatever the name
        for (name in listOf("Sunset.swatches", "old.aco", "colours.ase")) assertEquals(name, FileKind.Palette, fileKind(name, null))
        assertEquals(FileKind.Palette, fileKind("download", "ASEF".toByteArray(Charsets.ISO_8859_1)))
        // plugins, every ending
        for (name in listOf("Tools.craft-plugin", "a.procraft-plugin", "b.tooncraft-plugin", "c.PROCRAFTPLUGIN")) {
            assertEquals(name, FileKind.Plugin, fileKind(name, zip))
        }
        // artworks: our own, layered files, pictures, and what has no name
        for ((name, head) in listOf("Art.procraft" to zip, "Art.procreate" to zip, "layers.psd" to null, "photo.png" to png, null to zip)) {
            assertEquals("$name", FileKind.Artwork, fileKind(name, head))
        }
    }

    @Test
    fun a_zip_is_known_by_its_first_bytes() {
        assertTrue(isZip(zip))
        assertFalse(isZip(png))
        assertFalse(isZip(byteArrayOf('P'.code.toByte())))
        assertFalse(isZip(null))
    }

    @Test
    fun a_brush_file_waits_in_the_folder_both_interfaces_read() {
        val files = File(System.getProperty("java.io.tmpdir"), "pocket-opened-${System.nanoTime()}").apply { mkdirs() }
        try {
            assertEquals("pending-brushes", PENDING_BRUSH_FOLDER)
            val dir = File(files, PENDING_BRUSH_FOLDER)
            val copy = File(files, "copy.tmp").apply { writeBytes(zip) }
            assertTrue(keepPendingBrushFile(dir, copy, "Inks.brushset"))
            assertFalse("moved, not left behind", copy.exists())
            // as the full interface takes it as a canvas opens: by its own name, its ending kept
            val (f, name) = takePendingBrushFile(dir)!!
            assertTrue(name.endsWith("-Inks.brushset"))
            assertEquals("Inks.brushset", name.substringAfter('-'))
            assertTrue(zip.contentEquals(f.readBytes()))
            f.delete()
            assertNull(takePendingBrushFile(dir))
        } finally {
            files.deleteRecursively()
        }
    }
}
