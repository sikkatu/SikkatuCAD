// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ApiSettingsTest {
    @Test
    fun everythingIsOffByDefault() {
        val s = ApiSettings(MapStore())
        assertFalse(s.httpEnabled)
        assertFalse(s.intentEnabled)
        assertEquals(8765, s.port)
    }

    @Test
    fun theTokenIsMadeOnceKeptAndReplaceable() {
        val store = MapStore()
        val s = ApiSettings(store)
        val t = s.token
        assertEquals(64, t.length)
        assertTrue(t.all { it in "0123456789abcdef" })
        assertEquals(t, s.token)
        assertEquals("kept across instances", t, ApiSettings(store).token)
        val n = s.regenerateToken()
        assertNotEquals(t, n)
        assertEquals(n, ApiSettings(store).token)
        assertNotEquals(ApiSettings(MapStore()).token, ApiSettings(MapStore()).token)
    }

    @Test
    fun aDamagedTokenIsReplaced() {
        val store = MapStore()
        store.put("token", "short")
        assertEquals(64, ApiSettings(store).token.length)
    }

    @Test
    fun portsAreChecked() {
        val s = ApiSettings(MapStore())
        s.port = 9000
        assertEquals(9000, s.port)
        for (bad in listOf(0, 80, 1023, 65536, -1)) {
            try {
                s.port = bad
                throw AssertionError("port $bad was accepted")
            } catch (_: IllegalArgumentException) {
            }
        }
        assertEquals(9000, s.port)
        val broken = MapStore().also { it.put("port", 5) }
        assertEquals("a damaged value falls back to the default", 8765, ApiSettings(broken).port)
        assertTrue(ApiSettings.isValidPort(1024) && ApiSettings.isValidPort(65535))
    }

    @Test
    fun switchesAreRemembered() {
        val store = MapStore()
        ApiSettings(store).apply { httpEnabled = true; intentEnabled = true }
        assertTrue(ApiSettings(store).httpEnabled && ApiSettings(store).intentEnabled)
    }
}
