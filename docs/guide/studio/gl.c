/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* SPDX-FileCopyrightText: 2026 Sikkatu */

/*
 * The OpenGL ES of the app on this computer: what scenes/RealGl.kt names is handed on to the libraries of Mesa, which draw
 * without a screen and without a graphics card. Each 3D view has a context of its own and draws into a buffer of four samples
 * for each pixel; what is read from it is their mean, so that edges are smooth.
 */
#include <EGL/egl.h>
#include <GLES3/gl3.h>
#include <jni.h>
#include <string.h>

#define GL20(type, name) JNIEXPORT type JNICALL Java_com_sikkatu_sikkatucad_RealGles20_##name
#define GL30(type, name) JNIEXPORT type JNICALL Java_com_sikkatu_sikkatucad_RealGles30_##name
#define ADDRESS(buffer) ((buffer) ? (*e)->GetDirectBufferAddress(e, buffer) : 0)
#define OFFSET(o) ((void *)(long)(o))

GL20(void, glActiveTexture)(JNIEnv *e, jclass k, jint a0) { glActiveTexture(a0); }
GL20(void, glAttachShader)(JNIEnv *e, jclass k, jint a0, jint a1) { glAttachShader(a0, a1); }
GL20(void, glBindBuffer)(JNIEnv *e, jclass k, jint a0, jint a1) { glBindBuffer(a0, a1); }
GL20(void, glBindTexture)(JNIEnv *e, jclass k, jint a0, jint a1) { glBindTexture(a0, a1); }
GL20(void, glBlendFunc)(JNIEnv *e, jclass k, jint a0, jint a1) { glBlendFunc(a0, a1); }
GL20(void, glClear)(JNIEnv *e, jclass k, jint a0) { glClear(a0); }
GL20(void, glClearColor)(JNIEnv *e, jclass k, jfloat a0, jfloat a1, jfloat a2, jfloat a3) { glClearColor(a0, a1, a2, a3); }
GL20(void, glColorMask)(JNIEnv *e, jclass k, jboolean a0, jboolean a1, jboolean a2, jboolean a3) { glColorMask(a0, a1, a2, a3); }
GL20(void, glCompileShader)(JNIEnv *e, jclass k, jint a0) { glCompileShader(a0); }
GL20(jint, glCreateProgram)(JNIEnv *e, jclass k) { return glCreateProgram(); }
GL20(jint, glCreateShader)(JNIEnv *e, jclass k, jint a0) { return glCreateShader(a0); }
GL20(void, glDeleteProgram)(JNIEnv *e, jclass k, jint a0) { glDeleteProgram(a0); }
GL20(void, glDeleteShader)(JNIEnv *e, jclass k, jint a0) { glDeleteShader(a0); }
GL20(void, glDepthFunc)(JNIEnv *e, jclass k, jint a0) { glDepthFunc(a0); }
GL20(void, glDepthMask)(JNIEnv *e, jclass k, jboolean a0) { glDepthMask(a0); }
GL20(void, glDisable)(JNIEnv *e, jclass k, jint a0) { glDisable(a0); }
GL20(void, glDrawArrays)(JNIEnv *e, jclass k, jint a0, jint a1, jint a2) { glDrawArrays(a0, a1, a2); }
GL20(void, glEnable)(JNIEnv *e, jclass k, jint a0) { glEnable(a0); }
GL20(void, glEnableVertexAttribArray)(JNIEnv *e, jclass k, jint a0) { glEnableVertexAttribArray(a0); }
GL20(jint, glGetError)(JNIEnv *e, jclass k) { return glGetError(); }
GL20(void, glLinkProgram)(JNIEnv *e, jclass k, jint a0) { glLinkProgram(a0); }
GL20(void, glPolygonOffset)(JNIEnv *e, jclass k, jfloat a0, jfloat a1) { glPolygonOffset(a0, a1); }
GL20(void, glScissor)(JNIEnv *e, jclass k, jint a0, jint a1, jint a2, jint a3) { glScissor(a0, a1, a2, a3); }
GL20(void, glTexParameteri)(JNIEnv *e, jclass k, jint a0, jint a1, jint a2) { glTexParameteri(a0, a1, a2); }
GL20(void, glUniform1f)(JNIEnv *e, jclass k, jint a0, jfloat a1) { glUniform1f(a0, a1); }
GL20(void, glUniform1i)(JNIEnv *e, jclass k, jint a0, jint a1) { glUniform1i(a0, a1); }
GL20(void, glUniform2f)(JNIEnv *e, jclass k, jint a0, jfloat a1, jfloat a2) { glUniform2f(a0, a1, a2); }
GL20(void, glUniform3f)(JNIEnv *e, jclass k, jint a0, jfloat a1, jfloat a2, jfloat a3) { glUniform3f(a0, a1, a2, a3); }
GL20(void, glUniform4f)(JNIEnv *e, jclass k, jint a0, jfloat a1, jfloat a2, jfloat a3, jfloat a4) { glUniform4f(a0, a1, a2, a3, a4); }
GL20(void, glUseProgram)(JNIEnv *e, jclass k, jint a0) { glUseProgram(a0); }
GL20(void, glViewport)(JNIEnv *e, jclass k, jint a0, jint a1, jint a2, jint a3) { glViewport(a0, a1, a2, a3); }
GL20(void, glBufferData)(JNIEnv *e, jclass k, jint a, jint n, jobject b, jint u) { glBufferData(a, n, ADDRESS(b), u); }
GL20(void, glDrawElements)(JNIEnv *e, jclass k, jint a, jint n, jint t, jint o) { glDrawElements(a, n, t, OFFSET(o)); }
GL20(void, glTexImage2D)(JNIEnv *e, jclass k, jint a, jint l, jint i, jint w, jint h, jint z, jint f, jint t, jobject b) { glTexImage2D(a, l, i, w, h, z, f, t, ADDRESS(b)); }
GL20(void, glVertexAttribPointer)(JNIEnv *e, jclass k, jint i, jint n, jint t, jboolean z, jint s, jint o) { glVertexAttribPointer(i, n, t, z, s, OFFSET(o)); }
GL30(void, glBindVertexArray)(JNIEnv *e, jclass k, jint a0) { glBindVertexArray(a0); }
GL30(void, glUniform1ui)(JNIEnv *e, jclass k, jint a0, jint a1) { glUniform1ui(a0, a1); }
GL30(void, glTexImage2D)(JNIEnv *e, jclass k, jint a, jint l, jint i, jint w, jint h, jint z, jint f, jint t, jobject b) { glTexImage2D(a, l, i, w, h, z, f, t, ADDRESS(b)); }
GL30(void, glVertexAttribIPointer)(JNIEnv *e, jclass k, jint i, jint n, jint t, jint s, jint o) { glVertexAttribIPointer(i, n, t, s, OFFSET(o)); }

/* arrays and texts of Java, held while the call lasts */

#define WITH_INTS(call)                                      \
    jint *all = (*e)->GetIntArrayElements(e, a, 0);          \
    GLint *p = (GLint *)all + o;                             \
    call;                                                    \
    (*e)->ReleaseIntArrayElements(e, a, all, 0)

#define WITH_FLOATS(call)                                    \
    jfloat *all = (*e)->GetFloatArrayElements(e, a, 0);      \
    const GLfloat *p = all + o;                              \
    call;                                                    \
    (*e)->ReleaseFloatArrayElements(e, a, all, JNI_ABORT)

GL20(void, glGenBuffers)(JNIEnv *e, jclass k, jint n, jintArray a, jint o) { WITH_INTS(glGenBuffers(n, (GLuint *)p)); }
GL20(void, glGenTextures)(JNIEnv *e, jclass k, jint n, jintArray a, jint o) { WITH_INTS(glGenTextures(n, (GLuint *)p)); }
GL20(void, glGetProgramiv)(JNIEnv *e, jclass k, jint s, jint w, jintArray a, jint o) { WITH_INTS(glGetProgramiv(s, w, p)); }
GL20(void, glGetShaderiv)(JNIEnv *e, jclass k, jint s, jint w, jintArray a, jint o) { WITH_INTS(glGetShaderiv(s, w, p)); }
GL20(void, glUniform4fv)(JNIEnv *e, jclass k, jint l, jint n, jfloatArray a, jint o) { WITH_FLOATS(glUniform4fv(l, n, p)); }
GL20(void, glUniformMatrix4fv)(JNIEnv *e, jclass k, jint l, jint n, jboolean t, jfloatArray a, jint o) { WITH_FLOATS(glUniformMatrix4fv(l, n, t, p)); }
GL30(void, glGenVertexArrays)(JNIEnv *e, jclass k, jint n, jintArray a, jint o) { WITH_INTS(glGenVertexArrays(n, (GLuint *)p)); }

GL20(jstring, glGetProgramInfoLog)(JNIEnv *e, jclass k, jint p) {
    char log[8000] = "";
    glGetProgramInfoLog(p, sizeof log, 0, log);
    return (*e)->NewStringUTF(e, log);
}

GL20(jstring, glGetShaderInfoLog)(JNIEnv *e, jclass k, jint s) {
    char log[8000] = "";
    glGetShaderInfoLog(s, sizeof log, 0, log);
    return (*e)->NewStringUTF(e, log);
}

GL20(jint, glGetUniformLocation)(JNIEnv *e, jclass k, jint p, jstring name) {
    const char *n = (*e)->GetStringUTFChars(e, name, 0);
    jint at = glGetUniformLocation(p, n);
    (*e)->ReleaseStringUTFChars(e, name, n);
    return at;
}

GL20(void, glShaderSource)(JNIEnv *e, jclass k, jint s, jstring text) {
    const char *t = (*e)->GetStringUTFChars(e, text, 0);
    glShaderSource(s, 1, &t, 0);
    (*e)->ReleaseStringUTFChars(e, text, t);
}

/* ------------------------------------------------------------------ the views */

static struct {
    EGLContext context;
    int w, h;
    GLuint many, many_colour, many_depth; /* what the app draws into: four samples for each pixel */
    GLuint mean, mean_colour;             /* what is read: their mean */
} views[256];

static int now = -1;

static void buffers(int id, int w, int h) {
    if (!views[id].many) {
        glGenFramebuffers(1, &views[id].many);
        glGenFramebuffers(1, &views[id].mean);
        glGenRenderbuffers(1, &views[id].many_colour);
        glGenRenderbuffers(1, &views[id].many_depth);
        glGenRenderbuffers(1, &views[id].mean_colour);
    }
    glBindRenderbuffer(GL_RENDERBUFFER, views[id].many_colour);
    glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, w, h);
    glBindRenderbuffer(GL_RENDERBUFFER, views[id].many_depth);
    glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_DEPTH_COMPONENT24, w, h);
    glBindRenderbuffer(GL_RENDERBUFFER, views[id].mean_colour);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, h);
    glBindFramebuffer(GL_FRAMEBUFFER, views[id].mean);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, views[id].mean_colour);
    glBindFramebuffer(GL_FRAMEBUFFER, views[id].many);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, views[id].many_colour);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, views[id].many_depth);
    views[id].w = w;
    views[id].h = h;
}

GL20(jint, use)(JNIEnv *e, jclass k, jint id, jint w, jint h) {
    static EGLDisplay display;
    static EGLConfig config;
    static EGLSurface surface;
    if (!display) {
        display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
        if (!eglInitialize(display, 0, 0)) return -1;
        eglBindAPI(EGL_OPENGL_ES_API);
        EGLint wanted[] = {EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
                           EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_DEPTH_SIZE, 24, EGL_NONE};
        EGLint found;
        if (!eglChooseConfig(display, wanted, &config, 1, &found) || found < 1) return -2;
        EGLint size[] = {EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE};
        surface = eglCreatePbufferSurface(display, config, size);
    }
    int fresh = !views[id].context;
    if (fresh) {
        EGLint version[] = {EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE};
        views[id].context = eglCreateContext(display, config, 0, version);
    }
    if (!eglMakeCurrent(display, surface, surface, views[id].context)) return -3;
    now = id;
    if (views[id].w != w || views[id].h != h) {
        buffers(id, w, h);
        return fresh ? 1 : 2;
    }
    glBindFramebuffer(GL_FRAMEBUFFER, views[id].many);
    return 0;
}

/* the mean of the samples of a part of the view, ready to be read */
static void mean(int x, int y, int w, int h) {
    GLboolean scissor = glIsEnabled(GL_SCISSOR_TEST);
    glDisable(GL_SCISSOR_TEST);
    glBindFramebuffer(GL_READ_FRAMEBUFFER, views[now].many);
    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, views[now].mean);
    glBlitFramebuffer(x, y, x + w, y + h, x, y, x + w, y + h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    glBindFramebuffer(GL_FRAMEBUFFER, views[now].mean);
    if (scissor) glEnable(GL_SCISSOR_TEST);
}

GL20(void, glReadPixels)(JNIEnv *e, jclass k, jint x, jint y, jint w, jint h, jint f, jint t, jobject b) {
    mean(x, y, w, h);
    glReadPixels(x, y, w, h, f, t, ADDRESS(b));
    glBindFramebuffer(GL_FRAMEBUFFER, views[now].many);
}

GL20(void, flip)(JNIEnv *e, jclass k, jint w, jint h, jobject b) {
    static unsigned char held[65536];
    unsigned char *p = ADDRESS(b);
    int row = w * 4;
    mean(0, 0, w, h);
    glPixelStorei(GL_PACK_ALIGNMENT, 4);
    glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, p);
    glBindFramebuffer(GL_FRAMEBUFFER, views[now].many);
    for (int y = 0; y < h / 2; y++) {
        unsigned char *above = p + y * row, *below = p + (h - 1 - y) * row;
        memcpy(held, above, row);
        memcpy(above, below, row);
        memcpy(below, held, row);
    }
    for (long i = 0; i < (long)w * h; i++) { /* blue comes first in the bitmaps here */
        unsigned char red = p[i * 4];
        p[i * 4] = p[i * 4 + 2];
        p[i * 4 + 2] = red;
        p[i * 4 + 3] = 255;
    }
}
