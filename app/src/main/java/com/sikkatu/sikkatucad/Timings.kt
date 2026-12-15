// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * С28: how long something took, many times: the touches of the canvas, its snapping, its frames. Keeps the last
 * [capacity] samples (milliseconds); plain Kotlin, tested on the JVM.
 */
class Timings(private val capacity: Int = 4096) {
    private val samples = DoubleArray(capacity)
    private var count = 0
    private var next = 0

    @Synchronized
    fun add(ms: Double) {
        if (!ms.isFinite() || ms < 0.0) return
        samples[next] = ms
        next = (next + 1) % capacity
        if (count < capacity) count++
    }

    /** Adds the time since [startNs] (`System.nanoTime()`). */
    fun since(startNs: Long) = add((System.nanoTime() - startNs) / 1e6)

    @Synchronized
    fun clear() {
        count = 0
        next = 0
    }

    val size: Int @Synchronized get() = count

    @Synchronized
    private fun sorted(): DoubleArray = samples.copyOf(count).also { it.sort() }

    /** The time that [share] of the samples beat (0.95: p95); 0 without samples. */
    fun percentile(share: Double): Double {
        val s = sorted()
        if (s.isEmpty()) return 0.0
        return s[((s.size * share).toInt()).coerceIn(0, s.size - 1)]
    }

    fun average(): Double {
        val s = sorted()
        return if (s.isEmpty()) 0.0 else s.average()
    }

    fun worst(): Double = sorted().lastOrNull() ?: 0.0

    /** `{n, avg_ms, p95_ms, max_ms}`. */
    fun json(): JSONObject = JSONObject()
        .put("n", size)
        .put("avg_ms", round1(average()))
        .put("p95_ms", round1(percentile(0.95)))
        .put("max_ms", round1(worst()))

    private fun round1(x: Double) = Math.round(x * 10.0) / 10.0
}

/**
 * С28: the numbers of an "FPS test" as a file, so they can go into `docs/NOTES.md`: `measurements/<kind>-<time>.json`
 * in the app's own folder of the device (Android/data/com.sikkatu.sikkatucad/files). Also the peak of memory the process
 * had (`VmHWM`, what the kernel counted).
 */
object Measurements {
    /** The peak resident memory of the process, in MB (the high-water mark of `/proc/self/status`); 0 when unknown. */
    fun peakMemoryMb(status: File = File("/proc/self/status")): Long = runCatching {
        status.readLines().firstOrNull { it.startsWith("VmHWM:") }
            ?.split(Regex("\\s+"))?.getOrNull(1)?.toLongOrNull()?.let { it / 1024 } ?: 0L
    }.getOrDefault(0L)

    /** Writes [data] (with the time and the device) into [dir]; returns the file. */
    fun write(dir: File, kind: String, data: JSONObject, device: String, now: Date = Date()): File {
        dir.mkdirs()
        val stamp = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(now)
        val out = File(dir, "$kind-$stamp.json")
        data.put("kind", kind)
        data.put("at", SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ssZ", Locale.ROOT).format(now))
        data.put("device", device)
        out.writeText(data.toString(2), Charsets.UTF_8)
        return out
    }
}
