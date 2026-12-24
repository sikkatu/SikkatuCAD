// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import androidx.annotation.VisibleForTesting
import java.io.File

/** Records what a person says into a file of the kind that every phone and computer plays (AAC in M4A). */
class VoiceRecorder(private val context: Context) {
    private var recorder: MediaRecorder? = null
    private var since = 0L

    val isOn: Boolean get() = recorder != null

    /** How long it has been recording, seconds. */
    val seconds: Double get() = if (isOn) (SystemClock.elapsedRealtime() - since) / 1000.0 else 0.0

    fun start(to: File) {
        stop()
        val r = make(context)
        try {
            r.setAudioSource(MediaRecorder.AudioSource.MIC)
            r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            r.setAudioChannels(1)
            r.setAudioSamplingRate(44_100)
            r.setAudioEncodingBitRate(64_000)
            r.setOutputFile(to.path)
            r.prepare()
            r.start()
        } catch (t: Throwable) {
            r.release()
            throw t
        }
        since = SystemClock.elapsedRealtime()
        recorder = r
    }

    /** Ends it. The length in seconds; null: nothing was recorded (a touch that was let go at once). */
    fun stop(): Double? {
        val r = recorder ?: return null
        val long = seconds
        recorder = null
        val done = runCatching { r.stop() }
        r.release()
        return long.takeIf { done.isSuccess }
    }

    companion object {
        @VisibleForTesting
        var make: (Context) -> MediaRecorder = { c -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) MediaRecorder(c) else @Suppress("DEPRECATION") MediaRecorder() }

        /** `1:05`. */
        fun time(seconds: Double): String = seconds.toLong().let { "%d:%02d".format(it / 60, it % 60) }
    }
}

/** Plays one recording at a time; [changed] when it begins or ends. */
class VoicePlayer(private val changed: () -> Unit) {
    private var player: MediaPlayer? = null

    var file: File? = null
        private set

    fun toggle(f: File) {
        val same = file == f
        stop()
        if (same) return
        val p = MediaPlayer()
        val begun = runCatching {
            p.setDataSource(f.path)
            p.setOnCompletionListener { stop() }
            p.prepare()
            p.start()
        }
        if (begun.isFailure) {
            p.release()
            throw begun.exceptionOrNull()!!
        }
        player = p
        file = f
        changed()
    }

    fun stop() {
        val p = player ?: return
        player = null
        file = null
        runCatching { p.stop() }
        p.release()
        changed()
    }
}
