package io.github.artcraftandroid.procraft.canvas

import java.io.ByteArrayOutputStream
import java.io.InputStream

/**
 * Version 2 plugins' asks for a file (files.pick) and the system's file picker that answers them,
 * one at a time. An ask while the picker shows is answered as cancelled, as is one with no picker to
 * show, and every ask is answered once: with what was picked, or nothing. [ask] and [picked] run on
 * the main thread; [T] is what the picker hands back (a document's address on Android).
 */
class PluginFilePicks<T : Any>(private val answer: (plugin: String, request: ULong, picked: T?) -> Unit) {
    /** Shows the system's file picker for these types, true if it opened; null while there is none to show (no activity). */
    var opener: ((types: Array<String>) -> Boolean)? = null

    /** The plugin and request the picker shows for, until it answers. */
    private var asking: Pair<String, ULong>? = null

    /** Whether the picker shows for an ask. */
    val showing: Boolean get() = asking != null

    /** Plugin [plugin]'s request [request] for a file of the [accept] types (MIME types; none: any). */
    fun ask(plugin: String, request: ULong, accept: List<String>) {
        if (asking != null) {
            answer(plugin, request, null)
            return
        }
        asking = plugin to request
        val opened = runCatching { opener?.invoke(types(accept)) == true }.getOrDefault(false)
        if (!opened) picked(null)
    }

    /** What the picker gave for the ask it showed for ([file] null: cancelled). Nothing if none waits. */
    fun picked(file: T?) {
        val (plugin, request) = asking ?: return
        asking = null
        answer(plugin, request, file)
    }

    companion object {
        /** The most bytes of a picked file handed to a plugin: the most it can read back (the core's MOST_FILE, plugin_api.rs). */
        const val MOST_BYTES = 32 shl 20

        private val MIME = Regex("""(\*/\*|[a-z0-9][a-z0-9!#$&^_.+-]*/(\*|[a-z0-9][a-z0-9!#$&^_.+-]*))""")

        /** The types the picker takes for a plugin's [accept] list: its MIME types, cleaned, or any file if it names none. */
        fun types(accept: List<String>): Array<String> {
            val types = accept.map { it.trim().lowercase() }.filter { MIME.matches(it) }.distinct()
            return if (types.isEmpty() || "*/*" in types) arrayOf("*/*") else types.toTypedArray()
        }

        /** All of [input], or null if it holds more than [most] bytes. */
        fun readUpTo(input: InputStream, most: Int = MOST_BYTES): ByteArray? {
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) return out.toByteArray()
                if (n > most - out.size()) return null
                out.write(buffer, 0, n)
            }
        }

        /** The name a picked file is told by: the one its provider shows, else "file". */
        fun shownName(name: String?): String = name?.trim()?.takeIf { it.isNotEmpty() && '\u0000' !in it } ?: "file"
    }
}
