package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.PluginHeader
import io.github.artcraftandroid.procraft.core.PluginPlatform
import io.github.artcraftandroid.procraft.core.PluginRequest
import io.github.artcraftandroid.procraft.core.PluginResponse
import java.net.HttpURLConnection
import java.net.URL

/**
 * What version 2 plugins ask of Android (crates/core plugins/v2.rs): [wakeUp] when one changed
 * something the interface shows (called from a plugin's thread: it hops to the main thread
 * itself), its HTTP requests, made whole on the plugin's request thread, and the system's file and
 * folder pickers ([askFile] and [askFolder], from a plugin's thread too: what is picked comes back
 * through Plugins.filePicked and Plugins.folderPicked).
 */
class AndroidPluginPlatform(
    private val wakeUp: () -> Unit,
    private val askFolder: (plugin: String, request: ULong) -> Boolean,
    private val askFile: (plugin: String, request: ULong, accept: List<String>) -> Boolean,
) : PluginPlatform {
    override fun wake() = wakeUp()

    override fun fetch(request: PluginRequest): PluginResponse = try {
        val connection = URL(request.url).openConnection() as HttpURLConnection
        try {
            connection.requestMethod = request.method
            connection.connectTimeout = TIMEOUT_MS
            connection.readTimeout = TIMEOUT_MS
            // a redirect comes back as it was answered: the core follows it only to an address
            // the plugin may reach
            connection.instanceFollowRedirects = false
            for (header in request.headers) connection.setRequestProperty(header.name, header.value)
            if (request.body.isNotEmpty()) {
                connection.doOutput = true
                connection.outputStream.use { it.write(request.body) }
            }
            val status = connection.responseCode
            val stream = if (status >= 400) connection.errorStream else connection.inputStream
            val body = stream?.use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buffer = ByteArray(64 * 1024)
                while (out.size() < MOST_BODY) {
                    val n = input.read(buffer, 0, minOf(buffer.size, MOST_BODY - out.size()))
                    if (n < 0) break
                    out.write(buffer, 0, n)
                }
                out.toByteArray()
            } ?: ByteArray(0)
            val headers = connection.headerFields.flatMap { (name, values) ->
                if (name == null) emptyList() else values.map { PluginHeader(name, it) }
            }
            PluginResponse(status.toUShort(), headers, body, null)
        } finally {
            connection.disconnect()
        }
    } catch (e: Exception) {
        PluginResponse(0u, emptyList(), ByteArray(0), e.message ?: e.javaClass.simpleName)
    }

    override fun pickFile(plugin: String, request: ULong, accept: List<String>): Boolean = askFile(plugin, request, accept)

    override fun pickFolder(plugin: String, request: ULong): Boolean = askFolder(plugin, request)

    private companion object {
        const val TIMEOUT_MS = 30_000
        /** The most bytes of an answer handed to a plugin. */
        const val MOST_BODY = 32 shl 20
    }
}
