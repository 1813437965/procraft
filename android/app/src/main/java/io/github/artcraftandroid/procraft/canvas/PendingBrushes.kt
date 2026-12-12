package io.github.artcraftandroid.procraft.canvas

import java.io.File

// Files opened with the app that aren't artworks, as both interfaces (the full one and the phone's)
// take them in: brush files waiting in one folder for a canvas to open, whichever interface opens
// it; the endings plugins and other apps' brushes are known by.

/** The folder (in the app's files) brush files wait in for a canvas to open, in either interface. */
internal const val PENDING_BRUSH_FOLDER = "pending-brushes"

/** The endings of a plugin's file. */
internal val PLUGIN_FILE_ENDINGS = listOf(".craft-plugin", ".procraft-plugin", ".tooncraft-plugin", ".procraftplugin")

/** The endings of other apps' brush files: Photoshop's, GIMP's, Krita's and Clip Studio's. */
internal val OTHER_BRUSH_FILE_EXTENSIONS = listOf("abr", "gbr", "gih", "vbr", "kpp", "bundle", "sut", "sutg")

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

/**
 * Puts the brush file [file], called [name], in [dir] to wait for a canvas (see
 * [pendingBrushFileName]): moved, else copied. Whether it is there.
 */
internal fun keepPendingBrushFile(dir: File, file: File, name: String): Boolean {
    dir.mkdirs()
    val to = File(dir, pendingBrushFileName(System.nanoTime(), name))
    return file.renameTo(to) || runCatching { file.copyTo(to) }.isSuccess
}
