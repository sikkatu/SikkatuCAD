// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.app.Application
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.time.Duration
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowActivity
import org.robolectric.shadows.ShadowDialog

/**
 * The real screens of the app with the real core, on this computer: a test does what a person does on the tablet (presses
 * a button by its words, turns the tablet, answers "Save as") and looks at what is left of the work.
 *
 * The core has to be built for this computer, see `app/build.gradle.kts`. All tests of this kind share the settings below:
 * another set would be another copy of Android in the same process, and that one cannot load the core a second time.
 * Nothing is really painted (LEGACY) and Android's own cryptography is left out: these are libraries that do not exist for
 * every computer, and the tests run wherever the core does.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = ScreenTest.TABLET)
@GraphicsMode(GraphicsMode.Mode.LEGACY)
@ConscryptMode(ConscryptMode.Mode.OFF)
abstract class ScreenTest {

    @get:Rule
    val folder = TemporaryFolder()

    protected val app: Application get() = RuntimeEnvironment.getApplication()

    /** The core as a library for this computer. */
    private val library = File(System.getProperty("hostCoreDir").orEmpty(), System.mapLibraryName("cadbridge"))

    /** Without the core there is nothing to test: the test is skipped, but in CI it fails. */
    @Before
    fun theCoreIsThere() {
        val advice = "no $library: build the core first, see app/build.gradle.kts"
        if (System.getenv("CI") != null) assertTrue(advice, library.isFile) else assumeTrue(advice, library.isFile)
    }

    @After
    fun nothingStaysOpen() {
        if (!library.isFile) return
        forget()
        ViewerMemory.closedByUser()
        AppLanguageContext.save(app, "")
        CadBridge.api("""{"op":"close_all"}""", false)
    }

    /** What is left of the open drawing in the memory of the process goes, as when Android takes the process away. */
    protected fun forget() {
        OpenDrawing.close()
        worked()
    }

    // ---- time

    /** The screen and what works for it go on until [done]. */
    protected fun until(what: String, seconds: Long = 60, done: () -> Boolean) {
        val end = System.nanoTime() + seconds * 1_000_000_000L
        while (!done()) {
            if (System.nanoTime() > end) fail("$seconds s have passed without this: $what")
            pass(25)
            Thread.sleep(5)
        }
    }

    /** Lets [ms] milliseconds go by for the screen (the screens look at the core every second). */
    protected fun pass(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))

    /** Everything the main screen has asked its worker for is done and shown. */
    protected fun worked() = repeat(3) {
        val done = AtomicBoolean()
        OpenDrawing.worker.execute { done.set(true) }
        until("the worker is free") { done.get() }
        pass(1)
    }

    // ---- files

    /** A copy of a drawing or model of the fixtures of the core, under the name [name]. */
    protected fun copyOf(fixture: String, name: String = fixture): File {
        val source = listOf("../rust-bridge", "rust-bridge").map { File(it, "tests/fixtures/$fixture") }.first { it.isFile }
        return source.copyTo(File(folder.root, name), overwrite = true)
    }

    /** The same as a file of an exchange folder: `FOLDER/NAME` in the directory of the API. */
    protected fun published(fixture: String, name: String): File =
        copyOf(fixture).copyTo(File(ApiRuntime.apiDir(app), name).apply { parentFile!!.mkdirs() }, overwrite = true)

    /** The document that the system's "Save as" makes: it is there, and empty. */
    protected fun newDocument(name: String): File = File(folder.root, name).apply { writeBytes(ByteArray(0)) }

    /** Opens [file] beside the screens and closes it again. */
    protected fun <T> inside(file: File, look: (Long) -> T): T {
        val session = CadBridge.open(file.path).getOrThrow()
        try {
            return look(session)
        } finally {
            CadBridge.close(session)
        }
    }

    /** How many objects the drawing [file] has. */
    protected fun objectsIn(file: File): Int = inside(file) { DrawingEditor(it).scene(file.name).getOrThrow().entities.size }

    protected fun textsIn(file: File): List<String> = inside(file) { s -> CadBridge.extractTexts(s).getOrThrow().map { it.text } }

    // ---- the main screen

    protected fun main(intent: Intent = Intent(Intent.ACTION_MAIN)): ActivityController<MainActivity> =
        Robolectric.buildActivity(MainActivity::class.java, intent).setup().also { worked() }

    protected fun viewOf(file: File): Intent = Intent(Intent.ACTION_VIEW, Uri.fromFile(file))

    /** The main screen with the drawing [file], as a file manager opens it. */
    protected fun mainWith(file: File): ActivityController<MainActivity> = main(viewOf(file)).also { opened(file.name) }

    protected fun opened(name: String) =
        until("$name is open") { OpenDrawing.document != null && OpenDrawing.fileName.orEmpty().startsWith(name.substringBeforeLast('.')) }

    /** How many objects the drawing on the main screen has. */
    protected val shown: Int get() = OpenDrawing.document?.entities?.size ?: -1

    protected val MainActivity.canvas: DxfCanvasView get() = findViewById(R.id.dxfCanvasView)

    protected val MainActivity.status: String get() = findViewById<TextView>(R.id.statusText).text.toString()

    /**
     * Asks for one edit, by the way that every tool of the panel "Edit" goes; the worker makes it. With [show] the panel
     * of the object that it made comes afterwards, as after drawing one.
     */
    protected fun MainActivity.ask(show: Boolean = false, what: (DrawingEditor) -> Result<JSONObject>) {
        MainActivity::class.java.declaredMethods.single { it.name == "runEdit" }.apply { isAccessible = true }.invoke(this, "Edit", show, null, false, what)
    }

    protected fun MainActivity.edit(show: Boolean = false, what: (DrawingEditor) -> Result<JSONObject>) {
        val before = OpenDrawing.lastRev
        ask(show, what)
        until("the edit is made") { OpenDrawing.lastRev != before }
        worked()
    }

    /** A line drawn on the main screen. */
    protected fun MainActivity.addLine() {
        val before = shown
        edit { line(it) }
        assertEquals("a line more", before + 1, shown)
    }

    protected fun line(ed: DrawingEditor): Result<JSONObject> = ed.add("LINE", "0", JSONObject("""{"start":[0,0],"end":[1000,1000]}"""))

    // ---- the 3D viewer

    /** The 3D viewer with the model [file], as the main screen starts it. */
    protected fun viewerWith(file: File): ActivityController<Viewer3dActivity> = viewerOf(file).also { ready(it.get()) }

    /** The viewer on its way to [file], which may not open. */
    protected fun viewerOf(file: File): ActivityController<Viewer3dActivity> {
        val uri = Uri.fromFile(file)
        ViewerMemory.opened(uri.toString(), file.name)
        val intent = Intent(app, Viewer3dActivity::class.java).setData(uri).putExtra(Viewer3dActivity.EXTRA_TITLE, file.name)
        return Robolectric.buildActivity(Viewer3dActivity::class.java, intent).setup()
    }

    /** The viewer has nothing under way: the model is loaded, an edit is made and shown, a file is written. */
    protected fun ready(viewer: Viewer3dActivity) {
        val edit = viewer.findViewById<View>(R.id.actionIfcEdit)
        until("the viewer is ready; it says \"${viewer.banner}\"") { edit.isShown && edit.isEnabled }
    }

    protected val Viewer3dActivity.banner: String get() = findViewById<TextView>(R.id.bannerText).text.toString()

    /** The editor of the model on the screen. */
    protected val Viewer3dActivity.model: IfcEditor get() = privately("ifcEditor")

    /** One edit, by the way that every tool of the panel "Edit" goes. */
    protected fun Viewer3dActivity.edit(what: (IfcEditor) -> Result<JSONObject>) {
        Viewer3dActivity::class.java.declaredMethods.single { it.name == "runEdit" }.apply { isAccessible = true }.invoke(this, "Edit", null, what)
        ready(this)
        assertTrue("the edit is made; the viewer says \"$banner\"", hasUnsavedEdits())
    }

    protected fun <T> Any.privately(field: String): T {
        @Suppress("UNCHECKED_CAST")
        return javaClass.getDeclaredField(field).apply { isAccessible = true }.get(this) as T
    }

    // ---- what a person does

    private fun everyView(root: View): List<View> =
        listOf(root) + if (root is ViewGroup) (0 until root.childCount).flatMap { everyView(root.getChildAt(it)) } else emptyList()

    protected fun views(screen: Activity): List<View> = views(screen.window.decorView)

    protected fun views(root: View): List<View> = everyView(root).filter { it.isShown }

    /** Presses the button with these words. */
    protected fun press(screen: Activity, words: String) {
        val button = views(screen).filterIsInstance<TextView>().firstOrNull { it.isClickable && it.text.toString() == words }
        assertNotNull("a button \"$words\"", button)
        button!!.performClick()
        pass(200) // a panel comes or goes
        worked()
    }

    protected fun press(screen: Activity, @StringRes words: Int) = press(screen, screen.getString(words))

    /** Opens a panel of the bar at the bottom and presses a button in it. */
    protected fun press(screen: Activity, panel: Int, words: String) {
        screen.findViewById<View>(panel).performClick()
        pass(200)
        press(screen, words)
    }

    protected fun press(screen: Activity, panel: Int, @StringRes words: Int) = press(screen, panel, screen.getString(words))

    /** The words of the question on the screen, null when nothing is asked. */
    protected fun question(): String? {
        val dialog = ShadowDialog.getLatestDialog()?.takeIf { it.isShowing } ?: return null
        return dialog.findViewById<TextView>(android.R.id.message)?.text?.toString().orEmpty()
    }

    /** Answers the question on the screen with one of its buttons (`AlertDialog.BUTTON_...`). */
    protected fun answer(button: Int) {
        (ShadowDialog.getLatestDialog() as AlertDialog).getButton(button).performClick()
        pass(50)
        worked()
    }

    /** The system asks where a file goes: the request, which the screen that is there later gets the answer to. */
    protected fun askedWhere(screen: Activity): ShadowActivity.IntentForResult {
        until("the system asks where the file goes") { shadowOf(screen).peekNextStartedActivityForResult() != null }
        var last = shadowOf(screen).nextStartedActivityForResult
        while (true) last = shadowOf(screen).nextStartedActivityForResult ?: break
        assertEquals(Intent.ACTION_CREATE_DOCUMENT, last.intent.action)
        return last
    }

    /** The person chose [target], or went back without a choice (null). */
    protected fun choose(screen: ComponentActivity, request: ShadowActivity.IntentForResult, target: File?) {
        val result = if (target == null) Activity.RESULT_CANCELED else Activity.RESULT_OK
        screen.activityResultRegistry.dispatchResult(request.requestCode, result, target?.let { Intent().setData(Uri.fromFile(it)) })
        pass(1)
        worked()
    }

    /** The tablet is held upright. */
    protected fun turn(controller: ActivityController<*>) {
        RuntimeEnvironment.setQualifiers("w800dp-h1280dp-port-mdpi")
        controller.configurationChange()
        controller.get().window.setLayout(800, 1280) // a window here keeps the size that it was made with
        pass(100)
    }

    /** The person made the letters larger in the settings of Android: the system makes the screen anew. */
    protected fun largerLetters(controller: ActivityController<*>) {
        RuntimeEnvironment.setFontScale(1.3f)
        controller.configurationChange()
        madeAnew(controller)
    }

    /** A screen that was made anew comes into sight (Robolectric leaves this step to the test). */
    protected fun madeAnew(controller: ActivityController<*>) {
        controller.visible()
        pass(100)
        worked()
    }

    companion object {
        const val TABLET = "w1280dp-h800dp-land-mdpi"
    }
}
