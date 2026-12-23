// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.opengl.GLES20
import android.opengl.GLES30
import android.os.SystemClock
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Draws a [SceneLayer] over the model of a [GlSceneView]. All of it runs on the GL thread. */
class LayerPainter {
    private var layer: SceneLayer? = null
    private var dirty = false

    /** The stripes of the streams run. */
    var flows = false
        private set

    private var program = 0
    private var uView = -1
    private var uProj = -1
    private var uMode = -1
    private var uFlow = -1
    private val vao = IntArray(1)
    private val buffers = IntArray(2)

    /** The camera that the translucent triangles were put in order for. */
    private var orderedFor: FloatArray? = null
    private var veils = 0

    val isEmpty: Boolean get() = (layer?.vertices ?: 0) == 0

    /** The program of the layer is made when there is a layer for the first time: a model without one asks for nothing. */
    val ready: Boolean get() = program != 0

    fun set(l: SceneLayer?, runs: Boolean) {
        layer = l
        flows = runs && l != null
        dirty = true
    }

    /** A new GL context: what the old one had is gone. */
    fun forget() {
        program = 0
    }

    /** [linked]: the program of `layer3d` in this context; everything has to be uploaded into it. */
    fun created(linked: Int) {
        program = linked
        uView = GLES20.glGetUniformLocation(program, "uView")
        uProj = GLES20.glGetUniformLocation(program, "uProj")
        uMode = GLES20.glGetUniformLocation(program, "uMode")
        uFlow = GLES20.glGetUniformLocation(program, "uFlow")
        GLES30.glGenVertexArrays(1, vao, 0)
        GLES20.glGenBuffers(2, buffers, 0)
        dirty = true
    }

    private fun upload(l: SceneLayer) {
        dirty = false
        orderedFor = null
        GLES30.glBindVertexArray(vao[0])
        GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, buffers[0])
        l.data.position(0)
        GLES20.glBufferData(GLES20.GL_ARRAY_BUFFER, l.vertices * SceneLayer.STRIDE, l.data, GLES20.GL_STATIC_DRAW)
        GLES20.glEnableVertexAttribArray(0)
        GLES20.glVertexAttribPointer(0, 3, GLES20.GL_FLOAT, false, SceneLayer.STRIDE, 0)
        GLES20.glEnableVertexAttribArray(1)
        GLES30.glVertexAttribIPointer(1, 1, GLES20.GL_UNSIGNED_INT, SceneLayer.STRIDE, 12)
        GLES20.glEnableVertexAttribArray(2)
        GLES20.glVertexAttribPointer(2, 4, GLES20.GL_UNSIGNED_BYTE, true, SceneLayer.STRIDE, 16)
        GLES20.glEnableVertexAttribArray(3)
        GLES20.glVertexAttribPointer(3, 1, GLES20.GL_FLOAT, false, SceneLayer.STRIDE, 20)
        GLES20.glBindBuffer(GLES20.GL_ELEMENT_ARRAY_BUFFER, buffers[1])
        GLES30.glBindVertexArray(0)
    }

    /** What is translucent goes from the back to the front, or the colours of layers on one another come out wrong. */
    private fun order(l: SceneLayer, view: FloatArray) {
        if (orderedFor?.contentEquals(view) == true) return
        orderedFor = view.copyOf()
        val order = l.farFirst(view)
        veils = order.size
        if (veils == 0) return
        val b = ByteBuffer.allocateDirect(order.size * 4).order(ByteOrder.nativeOrder())
        b.asIntBuffer().put(order)
        GLES20.glBufferData(GLES20.GL_ELEMENT_ARRAY_BUFFER, order.size * 4, b, GLES20.GL_DYNAMIC_DRAW)
    }

    /** Over the depth of the model as it is; [ids]: the pass that finds what is under a finger. Leaves its program in use. */
    fun draw(ids: Boolean, view: FloatArray, proj: FloatArray) {
        val l = layer ?: return
        if (isEmpty || !ready) return
        if (dirty) upload(l)
        GLES20.glUseProgram(program)
        GLES20.glUniformMatrix4fv(uView, 1, false, view, 0)
        GLES20.glUniformMatrix4fv(uProj, 1, false, proj, 0)
        GLES20.glUniform1f(uFlow, if (flows) (SystemClock.uptimeMillis() % PERIOD_MS) / PERIOD_MS.toFloat() else 0f)
        GLES20.glUniform1i(uMode, if (ids) 2 else 0)
        GLES30.glBindVertexArray(vao[0])
        GLES20.glEnable(GLES20.GL_DEPTH_TEST)
        if (ids) {
            GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, l.solids + l.veils)
        } else {
            GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, l.solids)
            GLES20.glUniform1i(uMode, 1)
            GLES20.glEnable(GLES20.GL_BLEND)
            GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
            GLES20.glDepthMask(false)
            // the lowest layer lies on its slab: without this the two fight for the same pixels
            GLES20.glDepthFunc(GLES20.GL_LEQUAL)
            order(l, view)
            if (veils > 0) GLES20.glDrawElements(GLES20.GL_TRIANGLES, veils, GLES20.GL_UNSIGNED_INT, 0)
            GLES20.glDrawArrays(GLES20.GL_LINES, l.solids + l.veils, l.lines)
            GLES20.glDepthFunc(GLES20.GL_LESS)
            GLES20.glDepthMask(true)
            GLES20.glDisable(GLES20.GL_BLEND)
        }
        GLES30.glBindVertexArray(0)
    }

    companion object {
        /** A stripe goes by in this time. */
        private const val PERIOD_MS = 1400L

        /** Between two pictures of running stripes: smooth enough, and half the work of every frame of the screen. */
        const val FRAME_MS = 33L
    }
}
