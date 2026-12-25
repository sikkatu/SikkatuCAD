// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.opengl.GLES20
import android.opengl.GLES30

/**
 * A picture with four samples to a pixel, for what is made of thin lines. It is drawn aside and put on the screen when it
 * is ready; the screen itself has one sample to a pixel, so whatever has no thin lines costs what it did. A device that
 * cannot do it draws as before. GL thread only.
 */
class SmoothTarget {
    private var frame = 0
    private val parts = IntArray(2)
    private var width = 0
    private var height = 0

    /** The device refused once: it is not asked again. */
    private var refused = false

    /** The context is a new one: what the old one had is gone with it. */
    fun forget() {
        frame = 0
        refused = false
    }

    /** What is drawn from now on goes aside. False: it goes to the screen. */
    fun begin(w: Int, h: Int): Boolean {
        if (refused) return false
        if (frame == 0 || w != width || h != height) make(w, h)
        if (refused) return false
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, frame)
        return true
    }

    private fun make(w: Int, h: Int) {
        width = w
        height = h
        val most = IntArray(1)
        GLES20.glGetIntegerv(GLES30.GL_MAX_SAMPLES, most, 0)
        if (frame == 0) {
            val f = IntArray(1)
            GLES20.glGenFramebuffers(1, f, 0)
            frame = f[0]
            GLES20.glGenRenderbuffers(2, parts, 0)
        }
        while (GLES20.glGetError() != GLES20.GL_NO_ERROR) Unit
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, frame)
        for ((i, kind) in listOf(GLES30.GL_RGBA8, GLES30.GL_DEPTH_COMPONENT24).withIndex()) {
            GLES20.glBindRenderbuffer(GLES20.GL_RENDERBUFFER, parts[i])
            GLES30.glRenderbufferStorageMultisample(GLES20.GL_RENDERBUFFER, minOf(SAMPLES, most[0]), kind, w, h)
            val to = if (i == 0) GLES20.GL_COLOR_ATTACHMENT0 else GLES20.GL_DEPTH_ATTACHMENT
            GLES20.glFramebufferRenderbuffer(GLES20.GL_FRAMEBUFFER, to, GLES20.GL_RENDERBUFFER, parts[i])
        }
        val whole = GLES20.glCheckFramebufferStatus(GLES20.GL_FRAMEBUFFER) == GLES20.GL_FRAMEBUFFER_COMPLETE
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, 0)
        refused = most[0] < 2 || !whole || GLES20.glGetError() != GLES20.GL_NO_ERROR
    }

    /** Puts the picture on the screen. False: the device cannot, and the screen has to be drawn as before. */
    fun show(): Boolean {
        while (GLES20.glGetError() != GLES20.GL_NO_ERROR) Unit
        GLES20.glBindFramebuffer(GLES30.GL_READ_FRAMEBUFFER, frame)
        GLES20.glBindFramebuffer(GLES30.GL_DRAW_FRAMEBUFFER, 0)
        GLES30.glBlitFramebuffer(0, 0, width, height, 0, 0, width, height, GLES20.GL_COLOR_BUFFER_BIT, GLES20.GL_NEAREST)
        refused = GLES20.glGetError() != GLES20.GL_NO_ERROR
        // the samples are of no more use: a tablet need not write them out
        GLES30.glInvalidateFramebuffer(GLES30.GL_READ_FRAMEBUFFER, 2, intArrayOf(GLES20.GL_COLOR_ATTACHMENT0, GLES20.GL_DEPTH_ATTACHMENT), 0)
        GLES20.glBindFramebuffer(GLES20.GL_FRAMEBUFFER, 0)
        return !refused
    }

    private companion object {
        const val SAMPLES = 4
    }
}
