// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.util.Date

/** С28: the times of touches, snaps and frames, and the file the FPS test writes. */
class TimingsTest {
    @Test
    fun p95AverageAndWorst() {
        val t = Timings()
        for (i in 1..100) t.add(i.toDouble())
        assertEquals(96.0, t.percentile(0.95), 0.0)
        assertEquals(50.5, t.average(), 1e-9)
        assertEquals(100.0, t.worst(), 0.0)
        t.add(Double.NaN)
        t.add(-1.0)
        assertEquals(100, t.size)
    }

    @Test
    fun onlyTheLastSamplesAreKept() {
        val t = Timings(capacity = 10)
        for (i in 1..25) t.add(i.toDouble())
        assertEquals(10, t.size)
        assertEquals(16.0, t.percentile(0.0), 0.0)
        assertEquals(0.0, Timings().percentile(0.95), 0.0)
    }

    @Test
    fun thePeakOfMemoryIsTheHighWaterMarkOfTheProcess() {
        val f = Files.createTempFile("status", "").toFile()
        f.writeText("Name:\tapp\nVmPeak:\t 9000000 kB\nVmHWM:\t  524288 kB\nVmRSS:\t 100 kB\n")
        assertEquals(512L, Measurements.peakMemoryMb(f))
        assertEquals(0L, Measurements.peakMemoryMb(File("/no/such/file")))
        f.delete()
    }

    @Test
    fun theNumbersGoToAJsonFileWithTheDevice() {
        val dir = Files.createTempDirectory("measurements").toFile()
        val t = Timings().apply { add(5.0); add(7.0) }
        val out = Measurements.write(dir, "drawing", JSONObject().put("touch", t.json()), "Tablet X", Date(0))
        val back = JSONObject(out.readText())
        assertEquals("drawing", back.getString("kind"))
        assertEquals("Tablet X", back.getString("device"))
        assertEquals(2, back.getJSONObject("touch").getInt("n"))
        assertTrue(out.name.startsWith("drawing-"))
        dir.deleteRecursively()
    }
}
