// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import android.widget.Toast
import java.io.File
import kotlin.math.abs

/**
 * Hands a finished PDF to the system that prints. It has nothing to show itself and goes when the printing is over.
 *
 * It is a screen of its own because the system prints only for an activity that it finds behind the print service, and the
 * other screens stand behind a context in the language of the app ([AppLanguageContext]): from them it refuses.
 */
class PrintActivity : Activity() {
    /** The questions of the system about the paper and the printer have been over this screen. */
    private var left = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) return finish()
        val file = File(intent.getStringExtra(EXTRA_FILE).orEmpty())
        // the printer is told how large the paper is, so that it does not fit the pages to another one
        val attributes = PrintAttributes.Builder()
            .setMediaSize(PaperSize.of(intent.getFloatExtra(EXTRA_WIDTH, 595f) to intent.getFloatExtra(EXTRA_HEIGHT, 842f)))
            .setMinMargins(PrintAttributes.Margins.NO_MARGINS)
            .setColorMode(if (intent.getBooleanExtra(EXTRA_COLOR, true)) PrintAttributes.COLOR_MODE_COLOR else PrintAttributes.COLOR_MODE_MONOCHROME)
            .build()
        val manager = getSystemService(Context.PRINT_SERVICE) as? PrintManager
        val begun = runCatching { manager!!.print(file.nameWithoutExtension, Paper(file, intent.getIntExtra(EXTRA_PAGES, 1)), attributes) }
        if (begun.isFailure) {
            Toast.makeText(this, AppLanguageContext.wrap(this).getString(R.string.pl_no_printer), Toast.LENGTH_LONG).show()
            finish()
        }
    }

    override fun onPause() {
        super.onPause()
        left = true
    }

    override fun onResume() {
        super.onResume()
        if (left) finish()
    }

    /** The file is ready as it is, whatever the system asks about the layout. */
    private inner class Paper(private val file: File, private val count: Int) : PrintDocumentAdapter() {
        override fun onLayout(old: PrintAttributes?, new: PrintAttributes?, cancel: CancellationSignal?, callback: LayoutResultCallback, extras: Bundle?) {
            if (cancel?.isCanceled == true) return callback.onLayoutCancelled()
            val info = PrintDocumentInfo.Builder(file.name).setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT).setPageCount(count).build()
            callback.onLayoutFinished(info, old != new)
        }

        override fun onWrite(pages: Array<out PageRange>?, to: ParcelFileDescriptor, cancel: CancellationSignal?, callback: WriteResultCallback) {
            runCatching { file.inputStream().use { from -> ParcelFileDescriptor.AutoCloseOutputStream(to).use { from.copyTo(it) } } }
                .onSuccess { callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES)) }
                .onFailure { callback.onWriteFailed(it.message) }
        }

        override fun onFinish() = finish()
    }

    companion object {
        private const val EXTRA_FILE = "file"
        private const val EXTRA_WIDTH = "width"
        private const val EXTRA_HEIGHT = "height"
        private const val EXTRA_PAGES = "pages"
        private const val EXTRA_COLOR = "color"

        /** [points]: width and height of the first page. */
        fun intent(c: Context, file: File, points: Pair<Float, Float>, pages: Int, colored: Boolean): Intent = Intent(c, PrintActivity::class.java)
            .putExtra(EXTRA_FILE, file.path).putExtra(EXTRA_WIDTH, points.first).putExtra(EXTRA_HEIGHT, points.second).putExtra(EXTRA_PAGES, pages).putExtra(EXTRA_COLOR, colored)
    }
}

/** A page as the paper that a printer knows. */
object PaperSize {
    private val KNOWN = listOf(
        PrintAttributes.MediaSize.ISO_A0, PrintAttributes.MediaSize.ISO_A1, PrintAttributes.MediaSize.ISO_A2, PrintAttributes.MediaSize.ISO_A3, PrintAttributes.MediaSize.ISO_A4,
        PrintAttributes.MediaSize.ISO_A5, PrintAttributes.MediaSize.NA_LETTER, PrintAttributes.MediaSize.NA_LEGAL, PrintAttributes.MediaSize.NA_TABLOID,
    )

    /** [points]: width and height of the page. */
    fun of(points: Pair<Float, Float>): PrintAttributes.MediaSize {
        val (w, h) = points.first / 72 * 1000 to points.second / 72 * 1000
        fun same(a: Int, b: Float) = abs(a - b) < 40 // a millimetre
        for (m in KNOWN) {
            if (same(m.asPortrait().widthMils, w) && same(m.asPortrait().heightMils, h)) return m.asPortrait()
            if (same(m.asLandscape().widthMils, w) && same(m.asLandscape().heightMils, h)) return m.asLandscape()
        }
        val (mw, mh) = Math.round(w) to Math.round(h)
        return PrintAttributes.MediaSize("sikkatu_${mw}_$mh", "${Math.round(points.first / 72 * 25.4)} × ${Math.round(points.second / 72 * 25.4)}", mw, mh)
    }
}
