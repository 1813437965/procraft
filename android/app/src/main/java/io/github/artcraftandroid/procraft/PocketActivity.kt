package io.github.artcraftandroid.procraft

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import io.github.artcraftandroid.procraft.core.InterfaceChoice
import io.github.artcraftandroid.procraftpocket.PocketRoot
import io.github.artcraftandroid.procraftpocket.PocketViewModel

/**
 * The phone interface, Pocket, when it is the one chosen: [MainActivity] (the launcher's and the
 * files' way into the app) starts it, as a switch from the full interface does. Prefs' Pocket / Full
 * switches back, the open artwork taken along.
 */
class PocketActivity : ComponentActivity() {
    private val vm: PocketViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // the log's file first, as the full interface starts it
        AppLog.start(this)
        // the interface reaches under the system bars and keeps clear of them by their insets
        enableEdgeToEdge()
        val model = vm
        setContent {
            PocketRoot(model) { dir -> InterfaceSwitch.switch(this, InterfaceChoice.FULL, dir) }
        }
        // made again (turned, or the system ended the app meanwhile), what it was started with was done
        if (savedInstanceState == null) takeIn(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        takeIn(intent)
    }

    /**
     * What the interface was started with: an artwork the full one had open, the home screen's
     * Recent artwork, or a file opened with the app or shared to it.
     */
    private fun takeIn(intent: Intent?) {
        intent ?: return
        intent.getStringExtra(InterfaceSwitch.OPEN_ARTWORK)?.let { dir ->
            intent.removeExtra(InterfaceSwitch.OPEN_ARTWORK)
            vm.openFolder(dir)
            return
        }
        if (intent.action == io.github.artcraftandroid.procraft.gallery.RecentArtworkWidget.OPEN_RECENT) {
            intent.action = null
            vm.openMostRecent()
            return
        }
        val uri = when (intent.action) {
            Intent.ACTION_VIEW -> intent.data
            Intent.ACTION_SEND -> androidx.core.content.IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, android.net.Uri::class.java)
            else -> null
        } ?: return
        intent.action = null
        // brought in as Pocket's own Import does: an artwork to the gallery, brushes to the library,
        // a palette to the palettes
        vm.importFiles(listOf(uri)) { failed -> if (failed > 0) vm.tell("A file couldn't be imported.") }
    }
}
