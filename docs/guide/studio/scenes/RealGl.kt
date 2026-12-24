// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements

/**
 * The functions of OpenGL ES that the app calls, taken to the ones of this computer (`gl.c`): Robolectric's own do nothing.
 * When the app calls one that is not here yet, its picture stays empty: add it here and in `gl.c`.
 */
@Implements(android.opengl.GLES20::class)
class RealGles20 {
    companion object {
        @Implementation @JvmStatic external fun glActiveTexture(a0: Int)
        @Implementation @JvmStatic external fun glAttachShader(a0: Int, a1: Int)
        @Implementation @JvmStatic external fun glBindBuffer(a0: Int, a1: Int)
        @Implementation @JvmStatic external fun glBindTexture(a0: Int, a1: Int)
        @Implementation @JvmStatic external fun glBlendFunc(a0: Int, a1: Int)
        @Implementation @JvmStatic external fun glClear(a0: Int)
        @Implementation @JvmStatic external fun glClearColor(a0: Float, a1: Float, a2: Float, a3: Float)
        @Implementation @JvmStatic external fun glColorMask(a0: Boolean, a1: Boolean, a2: Boolean, a3: Boolean)
        @Implementation @JvmStatic external fun glCompileShader(a0: Int)
        @Implementation @JvmStatic external fun glCreateProgram(): Int
        @Implementation @JvmStatic external fun glCreateShader(a0: Int): Int
        @Implementation @JvmStatic external fun glDeleteProgram(a0: Int)
        @Implementation @JvmStatic external fun glDeleteShader(a0: Int)
        @Implementation @JvmStatic external fun glDepthFunc(a0: Int)
        @Implementation @JvmStatic external fun glDepthMask(a0: Boolean)
        @Implementation @JvmStatic external fun glDisable(a0: Int)
        @Implementation @JvmStatic external fun glDrawArrays(a0: Int, a1: Int, a2: Int)
        @Implementation @JvmStatic external fun glEnable(a0: Int)
        @Implementation @JvmStatic external fun glEnableVertexAttribArray(a0: Int)
        @Implementation @JvmStatic external fun glGetError(): Int
        @Implementation @JvmStatic external fun glLinkProgram(a0: Int)
        @Implementation @JvmStatic external fun glPolygonOffset(a0: Float, a1: Float)
        @Implementation @JvmStatic external fun glScissor(a0: Int, a1: Int, a2: Int, a3: Int)
        @Implementation @JvmStatic external fun glTexParameteri(a0: Int, a1: Int, a2: Int)
        @Implementation @JvmStatic external fun glUniform1f(a0: Int, a1: Float)
        @Implementation @JvmStatic external fun glUniform1i(a0: Int, a1: Int)
        @Implementation @JvmStatic external fun glUniform2f(a0: Int, a1: Float, a2: Float)
        @Implementation @JvmStatic external fun glUniform3f(a0: Int, a1: Float, a2: Float, a3: Float)
        @Implementation @JvmStatic external fun glUniform4f(a0: Int, a1: Float, a2: Float, a3: Float, a4: Float)
        @Implementation @JvmStatic external fun glUseProgram(a0: Int)
        @Implementation @JvmStatic external fun glViewport(a0: Int, a1: Int, a2: Int, a3: Int)
        @Implementation @JvmStatic external fun glBufferData(a: Int, n: Int, b: java.nio.Buffer?, u: Int)
        @Implementation @JvmStatic external fun glDrawElements(a: Int, n: Int, t: Int, o: Int)
        @Implementation @JvmStatic external fun glGenBuffers(n: Int, a: IntArray, o: Int)
        @Implementation @JvmStatic external fun glGenTextures(n: Int, a: IntArray, o: Int)
        @Implementation @JvmStatic external fun glGetProgramInfoLog(p: Int): String
        @Implementation @JvmStatic external fun glGetShaderInfoLog(p: Int): String
        @Implementation @JvmStatic external fun glGetProgramiv(p: Int, w: Int, a: IntArray, o: Int)
        @Implementation @JvmStatic external fun glGetShaderiv(p: Int, w: Int, a: IntArray, o: Int)
        @Implementation @JvmStatic external fun glGetUniformLocation(p: Int, n: String): Int
        @Implementation @JvmStatic external fun glReadPixels(x: Int, y: Int, w: Int, h: Int, f: Int, t: Int, b: java.nio.Buffer?)
        @Implementation @JvmStatic external fun glShaderSource(s: Int, t: String)
        @Implementation @JvmStatic external fun glTexImage2D(a: Int, l: Int, i: Int, w: Int, h: Int, z: Int, f: Int, t: Int, b: java.nio.Buffer?)
        @Implementation @JvmStatic external fun glUniform4fv(l: Int, n: Int, a: FloatArray, o: Int)
        @Implementation @JvmStatic external fun glUniformMatrix4fv(l: Int, n: Int, t: Boolean, a: FloatArray, o: Int)
        @Implementation @JvmStatic external fun glVertexAttribPointer(i: Int, n: Int, t: Int, z: Boolean, s: Int, o: Int)

        /** From now on the view number [id] is drawn, [w] x [h] pixels. 1: it is new, 2: it has another size, 0: as before, below 0: no graphics. */
        @JvmStatic external fun use(id: Int, w: Int, h: Int): Int

        /** The picture of the view that is drawn now, from the top row down, as a bitmap of Android has it. */
        @JvmStatic external fun flip(w: Int, h: Int, b: java.nio.Buffer)
        init { System.load(System.getProperty("studio.gl")!!) }
    }
}

@Implements(android.opengl.GLES30::class)
class RealGles30 {
    companion object {
        @Implementation @JvmStatic external fun glBindVertexArray(a0: Int)
        @Implementation @JvmStatic external fun glUniform1ui(a0: Int, a1: Int)
        @Implementation @JvmStatic external fun glGenVertexArrays(n: Int, a: IntArray, o: Int)
        @Implementation @JvmStatic external fun glTexImage2D(a: Int, l: Int, i: Int, w: Int, h: Int, z: Int, f: Int, t: Int, b: java.nio.Buffer?)
        @Implementation @JvmStatic external fun glVertexAttribIPointer(i: Int, n: Int, t: Int, s: Int, o: Int)
        init { System.load(System.getProperty("studio.gl")!!) }
    }
}
