package io.github.artcraftandroid.procraft

import android.content.Intent
import android.net.Uri
import io.github.artcraftandroid.procraft.core.InterfaceChoice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class InterfaceSwitchTest {
    private val context get() = RuntimeEnvironment.getApplication()

    @Test
    fun each_interface_has_its_own_activity() {
        assertEquals(MainActivity::class.java, InterfaceSwitch.activityFor(InterfaceChoice.FULL))
        assertEquals(PocketActivity::class.java, InterfaceSwitch.activityFor(InterfaceChoice.PHONE))
    }

    @Test
    fun prefs_row_is_pocket_or_full_and_only_pocket_leaves_the_full_interface() {
        assertEquals(listOf("Pocket", "Full"), InterfaceSwitch.CHOICES)
        assertEquals("Full", InterfaceSwitch.CHOICES[InterfaceSwitch.FULL_ROW])
        assertTrue(InterfaceSwitch.switchPicked(0))
        assertFalse(InterfaceSwitch.switchPicked(InterfaceSwitch.FULL_ROW))
        assertFalse(InterfaceSwitch.switchPicked(2))
        assertFalse(InterfaceSwitch.switchPicked(-1))
    }

    @Test
    fun each_download_starts_on_its_own_interface() {
        // regular ProCraft on the full interface, ProCraft Pocket (its own app ID) on the phone's
        val pocket = context.packageName.startsWith("io.github.artcraftandroid.procraftpocket")
        assertEquals(if (pocket) InterfaceChoice.PHONE else InterfaceChoice.FULL, InterfaceSwitch.buildDefault(context))
    }

    @Test
    fun a_switch_brings_the_other_interface_forward_with_the_artwork_open() {
        val i = InterfaceSwitch.intentFor(context, InterfaceChoice.PHONE, null, "/data/artworks/a1")
        assertEquals(PocketActivity::class.java.name, i.component?.className)
        assertEquals("/data/artworks/a1", i.getStringExtra(InterfaceSwitch.OPEN_ARTWORK))
        assertTrue(i.flags and Intent.FLAG_ACTIVITY_CLEAR_TOP != 0)
        assertTrue(i.flags and Intent.FLAG_ACTIVITY_SINGLE_TOP != 0)
        assertNull(i.action)
        assertNull(i.data)
    }

    @Test
    fun a_file_opened_with_the_app_goes_on_to_the_interface_chosen_readable() {
        val file = Uri.parse("content://files/picture.procreate")
        val opened = Intent(Intent.ACTION_VIEW).setDataAndType(file, "application/octet-stream").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val i = InterfaceSwitch.intentFor(context, InterfaceChoice.PHONE, opened, null)
        assertEquals(Intent.ACTION_VIEW, i.action)
        assertEquals(file, i.data)
        assertEquals("application/octet-stream", i.type)
        assertTrue(i.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)
        assertNull(i.getStringExtra(InterfaceSwitch.OPEN_ARTWORK))
        // a share's file rides in its extras
        val shared = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, file).setType("image/png")
        val j = InterfaceSwitch.intentFor(context, InterfaceChoice.PHONE, shared, null)
        assertEquals(Intent.ACTION_SEND, j.action)
        assertEquals(file, androidx.core.content.IntentCompat.getParcelableExtra(j, Intent.EXTRA_STREAM, Uri::class.java))
    }

    @Test
    fun the_light_interface_is_one_setting_for_both_interfaces() {
        // the full interface's own preferences file and name for it
        val full = context.getSharedPreferences("interface", android.content.Context.MODE_PRIVATE)
        val pocketOwn = context.getSharedPreferences("pocket_interface", android.content.Context.MODE_PRIVATE)
        full.edit().clear().commit()
        pocketOwn.edit().clear().commit()
        assertEquals("interface", io.github.artcraftandroid.procraftpocket.SHARED_PREFS_FILE)
        // what the phone interface kept alone before holds until set in the shared file
        pocketOwn.edit().putBoolean("light_interface", true).commit()
        assertTrue(io.github.artcraftandroid.procraftpocket.PocketPrefs(context).lightInterface)
        // set on the full interface: the phone's reads it
        full.edit().putBoolean("light_interface", false).commit()
        assertFalse(io.github.artcraftandroid.procraftpocket.PocketPrefs(context).lightInterface)
        // set on the phone's: the full one's file holds it
        io.github.artcraftandroid.procraftpocket.PocketPrefs(context).lightInterface = true
        assertTrue(full.getBoolean("light_interface", false))
    }
}
