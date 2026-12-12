package io.github.artcraftandroid.procraft

import android.app.Activity
import android.content.Context
import android.content.Intent
import io.github.artcraftandroid.procraft.core.InterfaceChoice

/**
 * Which of the app's two interfaces shows, the full one ([MainActivity]) or the phone's, Pocket
 * ([PocketActivity]), and the switch between them (Prefs' Pocket / Full). The choice is the core's,
 * kept in the app's folder, so both interfaces read and write the same one; each download starts
 * on its own until one is picked (R.bool.phone_interface_first).
 */
object InterfaceSwitch {
    /** An extra naming the folder of the artwork the interface switched to opens. */
    const val OPEN_ARTWORK = "io.github.artcraftandroid.procraft.OPEN_ARTWORK"

    /** Prefs' row: the interfaces it names, as the switch is called. */
    val CHOICES = listOf("Pocket", "Full")

    /** The row's choice in the full interface: Full. */
    const val FULL_ROW = 1

    /** Whether picking [index] on the full interface's row leaves for the phone's (picking Full does nothing). */
    fun switchPicked(index: Int): Boolean = index in CHOICES.indices && index != FULL_ROW

    /** The interface this download starts on until one is picked. */
    fun buildDefault(context: Context): InterfaceChoice =
        if (context.resources.getBoolean(R.bool.phone_interface_first)) InterfaceChoice.PHONE else InterfaceChoice.FULL

    /** The interface chosen (the download's own if none was picked, or the choice can't be read). */
    fun chosen(context: Context): InterfaceChoice {
        val default = buildDefault(context)
        return runCatching { io.github.artcraftandroid.procraft.core.interfaceChoice(context.filesDir.path, default) }
            .onFailure { AppLog.e("ProCraft", "reading the interface chosen", it) }
            .getOrDefault(default)
    }

    /** The activity showing [choice]. */
    fun activityFor(choice: InterfaceChoice): Class<out Activity> = when (choice) {
        InterfaceChoice.FULL -> MainActivity::class.java
        InterfaceChoice.PHONE -> PocketActivity::class.java
    }

    /**
     * What starts the interface [to]: the one already running brought forward rather than another
     * made; the file [from] was opened with (or shared) handed on, and the artwork in [artworkDir]
     * to open.
     */
    fun intentFor(context: Context, to: InterfaceChoice, from: Intent?, artworkDir: String?): Intent =
        Intent(context, activityFor(to)).apply {
            addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            if (from != null) {
                action = from.action
                setDataAndType(from.data, from.type)
                from.extras?.let { putExtras(it) }
                // what a file shared to the app may be read with
                addFlags(from.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION))
                clipData = from.clipData
            }
            if (artworkDir != null) putExtra(OPEN_ARTWORK, artworkDir)
        }

    /**
     * Switches [activity] to the interface [to], its artwork in [artworkDir] (saved and closed
     * already) opened there: the choice kept for the next start, the other interface started and
     * this one finished.
     */
    fun switch(activity: Activity, to: InterfaceChoice, artworkDir: String?) {
        runCatching { io.github.artcraftandroid.procraft.core.setInterfaceChoice(activity.filesDir.path, to) }
            .onFailure { AppLog.e("ProCraft", "keeping the interface chosen", it) }
            .getOrNull()
            ?.let { AppLog.w("ProCraft", "keeping the interface chosen: $it") }
        activity.startActivity(intentFor(activity, to, null, artworkDir))
        activity.finish()
    }
}
