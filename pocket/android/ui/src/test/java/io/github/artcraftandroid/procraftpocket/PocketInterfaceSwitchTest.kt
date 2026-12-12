package io.github.artcraftandroid.procraftpocket

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketInterfaceSwitchTest {
    @Test
    fun prefs_row_names_this_interface_first_and_the_full_one_second() {
        assertEquals(listOf("Pocket", "Full"), INTERFACE_CHOICES)
        assertEquals("Pocket", INTERFACE_CHOICES[INTERFACE_SHOWN])
    }

    @Test
    fun only_picking_the_other_interface_leaves_this_one() {
        assertTrue(interfaceSwitchPicked(1))
        assertFalse(interfaceSwitchPicked(INTERFACE_SHOWN))
        assertFalse(interfaceSwitchPicked(-1))
        assertFalse(interfaceSwitchPicked(INTERFACE_CHOICES.size))
    }
}
