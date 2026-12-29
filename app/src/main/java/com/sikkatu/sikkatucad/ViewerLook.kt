// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.widget.addTextChangedListener
import com.sikkatu.sikkatucad.databinding.ActivityViewer3dBinding
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin
import org.json.JSONArray
import org.json.JSONObject

/**
 * What the model on the screen of the 3D viewer looks like: the panel "View" (storeys and kinds of elements that are
 * shown, colours, cuts), the legend of the colours and the bar of the free cut. The state is a [Look]; every change of it
 * goes to the view as a [LookTable], the geometry stays where it is. The colours come from the core, on the worker.
 */
class ViewerLook(private val screen: AppCompatActivity, private val b: ActivityViewer3dBinding, private val host: Host) {

    interface Host {
        val session: Long
        val loaded: Viewer3dLoader.Loaded?
        /** The image id of the selected element, 0: none. */
        val selected: Int
        /** Elements are lit up (by a check, a note, a program): their colours go before the ones chosen here. */
        val lit: Boolean

        /** Nothing is lit up any more, and the model is loaded without it; [then] the rest. */
        fun unlight(then: () -> Unit)

        /** The height of the level cut in the frame of the mesh; null: there is none. */
        val level: Double?
        fun noLevel()

        fun work(job: () -> Unit)
        fun tell(message: String)
        fun select(id: Int)
        fun unselect()

        /** The panel "Find element" in place of this one. */
        fun find()

        /** A walk through the model begins. */
        fun walk()
        /** Something else is shown or hidden now. */
        fun changed()
        fun ask(title: String, fields: List<FormField>, then: (JSONObject) -> Unit)
        fun save(sheets: List<Table.Sheet>, ending: String)
    }

    var look = Look()
        private set

    /** What the core colours the model by at the next load; read by the worker. */
    @Volatile var request: String? = null
        private set

    private var paint: LookPaint? = null
    private var table: LookTable? = null

    /** Of the legend only its head is shown: on a phone it lies over the model. */
    private var folded = false

    /** Properties of the model that it can be coloured by, once they were asked for. */
    private var options: Pair<Viewer3dLoader.Loaded, List<JSONObject>>? = null
    private var asked = 0
    private val panel: SideColumn get() = b.sideContent

    /** The panel "View" is open. */
    var open = false

    val hidden: Int get() = table?.hidden ?: 0

    /** The element is on the screen, be it as a shadow. */
    fun shows(id: Int): Boolean = table?.shows(id) != false
    val askingForSurface: Boolean get() = asking
    private var asking = false

    init {
        b.btnCut.setOnClickListener { chooseCut() }
        b.cutLabel.setOnClickListener { askDepth() }
        b.btnCutFlip.setOnClickListener { look.cut?.let { cut(it.turnedOver()) } }
        b.btnCutOff.setOnClickListener { cut(null) }
        b.cutSeek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar, progress: Int, fromUser: Boolean) {
                val c = look.cut ?: return
                if (!fromUser) return
                val (lo, hi) = reach(c) ?: return
                look = look.copy(cut = CutPlane(c.normal, hi - (hi - lo) * progress / bar.max))
                showCut()
            }

            override fun onStartTrackingTouch(bar: SeekBar) {}
            override fun onStopTrackingTouch(bar: SeekBar) {}
        })
    }

    // ------------------------------------------------------------------ the state

    /** A look that was kept, or that a program asked for; the model with its colours is loaded after this. */
    fun begin(kept: Look) {
        look = kept
        request = kept.paint
    }

    /** What the model is about to look like: goes to the view together with the mesh. */
    fun tableFor(l: Viewer3dLoader.Loaded): LookTable {
        paint = l.paint
        if (look.paint != null && l.paint == null) {
            look = look.painted(null)
            request = null
            tellLater(R.string.look_gone)
        }
        if (look.only?.let { it >= (paint?.legend?.size ?: 0) } == true) look = look.copy(only = null)
        val t = makeTable(l)
        // what has just been made may be of a kind or on a storey that is hidden
        val own = l.mesh.elements.mapNotNull { e -> l.mesh.guidOf(e.id)?.let { it to e.id } }.toMap()
        if (known.isNotEmpty() && look.hides && own.any { (guid, id) -> guid !in known && t.signOf(id) == LookTable.HIDDEN }) {
            tellLater(R.string.look_new_hidden)
        }
        known = own.keys
        return t
    }

    /** Said after the message that the edit is made. */
    private fun tellLater(@StringRes words: Int) = b.root.post { if (!screen.isDestroyed) host.tell(screen.getString(words)) }

    /** The elements of the model that was on the screen last. */
    private var known: Set<String> = emptySet()

    /** Another element is selected, or none. */
    fun selectionChanged() {
        if (open) fill()
    }

    /** The model of [tableFor] is on the screen. */
    fun shown() {
        showCut(mark = false)
        show()
    }

    private fun makeTable(l: Viewer3dLoader.Loaded) =
        paint.takeIf { !host.lit }.let { p -> LookTable(l.mesh, l.groups, look, p, p?.takeIf { !it.meant }?.shown) }.also { table = it }

    private fun change(to: Look) {
        look = to
        apply()
    }

    private fun apply() {
        val l = host.loaded ?: return
        val t = makeTable(l)
        b.glView.setLook(t)
        // a shadow can stay chosen, but not where every colour is a thing of its own, as in the steps on site
        if (host.selected != 0 && !(if (t.paint?.meant == false) t.touches(host.selected) else t.shows(host.selected))) host.unselect()
        show()
    }

    private fun show() {
        showLegend()
        showNumbers()
        host.changed()
        if (open) fill()
    }

    fun showAll() = only(look.shown())

    /** Little is left on the screen, or all is there again: the camera goes near to what is left, and back afterwards. */
    private fun only(to: Look) {
        change(to)
        if (to.hides) b.glView.showLeft() else b.glView.backAgain()
    }

    /**
     * An element that someone asks for is seen, whatever was hidden before. A cut goes when nothing of an element is left
     * by it; with [middle] already when its middle is cut away, where its number stands.
     */
    fun reveal(guids: Collection<String>, middle: Boolean = false) {
        val l = host.loaded ?: return
        val ids = guids.mapNotNull { l.mesh.idOf(it) }
        val to = look.copy(
            storeys = look.storeys - ids.mapNotNull { l.groups?.storey(it)?.key }.toSet(),
            kinds = look.kinds - ids.mapNotNull { l.groups?.kind(it)?.key }.toSet(),
            elements = look.elements - guids.toSet(),
        )
        if (to != look) change(to)
        fun takes(c: CutPlane) = ids.any { id ->
            l.mesh.element(id)?.let { e ->
                if (middle) c.depth(0.5 * (e.lo[0] + e.hi[0]), 0.5 * (e.lo[1] + e.hi[1]), 0.5 * (e.lo[2] + e.hi[2])) < 0 else c.removes(e.lo, e.hi)
            } == true
        }
        if (host.level?.let { takes(CutPlane.level(it)) } == true) host.noLevel()
        if (look.cut?.moved(l.mesh.centre, -1)?.let(::takes) == true) cut(null)
    }

    private fun selectedGuid(): String? = host.loaded?.mesh?.guidOf(host.selected)

    private fun hideOne() = selectedGuid()?.let { change(look.copy(elements = look.elements + it)) }

    private fun onlyOne() {
        val l = host.loaded ?: return
        val own = selectedGuid() ?: return
        only(look.shown().copy(elements = l.mesh.elements.mapNotNull { l.mesh.guidOf(it.id) }.filter { it != own }.toSet()))
    }

    private fun invert() {
        val l = host.loaded ?: return
        val plain = LookTable(l.mesh, l.groups, look, null)
        val seen = l.mesh.elements.filter { plain.touches(it.id) }.mapNotNull { l.mesh.guidOf(it.id) }
        change(look.shown().copy(elements = seen.toSet()))
    }

    /** What the look asks of a picture of the core (`view`), so that it is what the person sees. */
    fun forView(): JSONObject {
        val out = JSONObject()
        val l = host.loaded ?: return out
        val planes = listOfNotNull(host.level?.let { CutPlane.level(it).moved(l.mesh.centre, 1) }, look.cut)
        if (planes.isNotEmpty()) out.put("section", JSONArray(planes.map { it.json() }))
        val t = table ?: return out
        fun of(sign: Int) = JSONArray(l.mesh.elements.filter { t.signOf(it.id) == sign }.mapNotNull { l.mesh.guidOf(it.id) })
        val filter = JSONObject()
        if (t.hidden > 0) filter.put("hide_guids", of(LookTable.HIDDEN))
        if (t.shadows) filter.put("pale_guids", of(LookTable.PALE))
        if (filter.length() > 0) out.put("filter", filter)
        if (t.paint != null) {
            look.paint?.let(::JSONObject)?.let { p -> for (k in p.keys()) if (k != TITLE) out.put(k, p.get(k)) }
            // the shadows are told by name, and the rest of what has no value is grey
            out.put("no_value", "grey").put("dim_others", false)
        }
        return out
    }

    // ------------------------------------------------------------------ colours

    /** [among]: only these keep their colours. */
    private fun paintBy(by: JSONObject?, among: Set<String>? = null) {
        // what was lit up before would be in the way of the colours that are asked for now
        if (by != null && host.lit) return host.unlight { paintBy(by, among) }
        val l = host.loaded ?: return
        val turn = ++asked
        if (by == null) {
            request = null
            paint = null
            change(look.painted(null))
            return
        }
        val text = by.toString()
        host.work {
            val got = Viewer3dLoader.paint(host.session, text, l.mesh)
            screen.runOnUiThread {
                if (screen.isDestroyed || turn != asked || host.loaded !== l) return@runOnUiThread
                got.onSuccess { p ->
                    if (p == null) return@onSuccess // an agent has changed the model: it is loaded again in a moment
                    request = text
                    paint = p
                    change(look.painted(by).copy(among = among))
                }.onFailure { host.tell(DrawingEditor.message(it)) }
            }
        }
    }

    private fun by(what: String): JSONObject = JSONObject().put("color_by", what)

    private fun isBy(what: String) = look.paint?.let { JSONObject(it).optString("color_by") } == what

    private fun withOptions(then: (List<JSONObject>) -> Unit) {
        val l = host.loaded ?: return
        options?.takeIf { it.first === l }?.let { return then(it.second) }
        host.work {
            val got = CadBridge.call(host.session, JSONObject().put("op", "color_options").put("max_reply_bytes", 0))
                .mapCatching { r -> r.getJSONArray("properties").let { a -> List(a.length()) { a.getJSONObject(it) } } }
            screen.runOnUiThread {
                if (screen.isDestroyed || host.loaded !== l) return@runOnUiThread
                got.onSuccess {
                    options = l to it
                    then(it)
                }.onFailure { host.tell(DrawingEditor.message(it)) }
            }
        }
    }

    private fun byProperty(p: JSONObject): JSONObject {
        val load = p.optBoolean("use_of_strength")
        val out = JSONObject().put("color_by", "property:${p.getString("path")}").put(TITLE, if (load) LOAD else p.getString("name"))
        if (p.optBoolean("numbers")) out.put("scale", true)
        return out
    }

    private fun chooseSize() {
        AlertDialog.Builder(screen)
            .setTitle(R.string.look_c_size)
            .setAdapter(CadUi.dialogItems(screen, SIZES.map { screen.getString(it.second) })) { _, i -> paintBy(by("measure:${SIZES[i].first}")) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** The properties of the file; one that stands in several sets under one name is one row, until its set is searched for. */
    private fun chooseProperty() = withOptions { all ->
        val merged = all.filter { it.has("sets") }.map { it.getString("name") }.toSet()
        val first = all.filter { (it.has("sets") || it.getString("name") !in merged) && it.optInt("distinct") > 1 }.sortedByDescending { it.optInt("count") }
        if (all.isEmpty()) {
            host.tell(screen.getString(R.string.look_props_none))
            return@withOptions
        }
        val dc = CadUi.dialogContext(screen)
        val box = LinearLayout(dc).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(8), dp(16), 0)
        }
        val search = EditText(dc).apply {
            setHint(R.string.look_props_search)
            isSingleLine = true
        }
        CadUi.styleInput(search)
        box.addView(search)
        var rows = first
        val adapter = CadUi.DarkList(dc, rows.map(::propertyRow), android.R.layout.simple_list_item_1)
        val list = ListView(dc)
        list.adapter = adapter
        box.addView(list, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(360)))
        search.addTextChangedListener { text ->
            val q = text?.toString()?.trim().orEmpty()
            rows = if (q.isEmpty()) first else all.filter { it.getString("path").contains(q, ignoreCase = true) }
            adapter.clear()
            adapter.addAll(rows.map(::propertyRow))
        }
        val dialog = AlertDialog.Builder(screen).setTitle(R.string.look_c_property).setView(box).setNegativeButton(R.string.s0134, null).create()
        list.setOnItemClickListener { _, _, i, _ ->
            dialog.dismiss()
            rows.getOrNull(i)?.let { paintBy(byProperty(it)) }
        }
        dialog.show()
    }

    private fun propertyRow(p: JSONObject): CharSequence {
        val set = if (p.has("sets")) screen.getString(R.string.look_prop_sets, p.getInt("sets")) else p.getString("set")
        val values = if (p.optBoolean("numbers") && p.has("min")) {
            val unit = unitWord(p.optString("unit"))
            val (lo, hi) = p.getDouble("min") to p.getDouble("max")
            (if (lo == hi) number(lo) else "${number(lo)} – ${number(hi)}") + if (unit.isEmpty()) "" else " $unit"
        } else {
            screen.getString(R.string.look_prop_values, p.optInt("distinct"))
        }
        return listOf(p.getString("name"), listOf(set, screen.getString(R.string.look_prop_count, p.optInt("count")), values).joinToString(" · ")).joinToString("\n")
    }

    /** The borders of the steps and the limit, as numbers of one's own. */
    private fun askScale() {
        val scale = paint?.scale ?: return
        val by = JSONObject(look.paint ?: return)
        host.ask(
            screen.getString(R.string.look_scale),
            listOf(
                FormField("breaks", screen.getString(R.string.look_breaks), FormField.Kind.TEXT, scale.breaks.joinToString(" ") { number(it, plain = true) }),
                FormField("limit", screen.getString(R.string.look_limit), FormField.Kind.TEXT, scale.limit?.let { number(it, plain = true) }.orEmpty()),
            ),
        ) { form ->
            val breaks = form.optString("breaks").split(' ', ';').filter { it.isNotBlank() }.map { it.replace(',', '.').toDoubleOrNull() }
            val limit = form.optString("limit").trim()
            val top = limit.replace(',', '.').toDoubleOrNull()
            if (breaks.any { it == null } || breaks.size > 10 || breaks.filterNotNull().zipWithNext().any { (a, b) -> a >= b } || (limit.isNotEmpty() && (top ?: 0.0) <= 0.0)) {
                host.tell(screen.getString(R.string.look_bad_breaks))
                return@ask
            }
            val own = (by.opt("scale") as? JSONObject ?: JSONObject()).put("unit", scale.unit)
            own.put("breaks", if (breaks.isEmpty()) JSONObject.NULL else JSONArray(breaks)).put("limit", top ?: false)
            paintBy(by.put("scale", own))
        }
    }

    // ------------------------------------------------------------------ the legend

    private fun showLegend() {
        val box = b.lookLegend
        val p = paint?.takeIf { it.meant && !host.lit }
        val t = table
        box.removeAllViews()
        box.visibility = if (p == null || t == null) View.GONE else View.VISIBLE
        if (p == null || t == null) return
        val unit = p.scale?.let { unitWord(it.unit) }.orEmpty()
        val head = LinearLayout(screen).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(8), dp(2), dp(2), 0)
        }
        head.addView(TextView(screen).apply {
            text = if (unit.isEmpty()) title() else "${title()}, $unit"
            setCompoundDrawablesRelativeWithIntrinsicBounds(if (folded) R.drawable.ic_unfold else R.drawable.ic_fold, 0, 0, 0)
            compoundDrawablePadding = dp(6)
            contentDescription = "$text. ${screen.getString(if (folded) R.string.look_unfold else R.string.look_fold)}"
            minHeight = dp(40)
            gravity = Gravity.CENTER_VERTICAL
            background = ripple()
            setOnClickListener {
                folded = !folded
                showLegend()
            }
            textSize = 14f
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            maxLines = 2
            ellipsize = android.text.TextUtils.TruncateAt.END
            CadUi.darkText(this)
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        if (p.scale != null) {
            head.addView(icon(R.drawable.ic_numbers, R.string.look_numbers, lit = look.numbers) { change(look.copy(numbers = !look.numbers)) })
            head.addView(icon(R.drawable.ic_sliders, R.string.look_scale) { askScale() })
        }
        head.addView(icon(R.drawable.ic_close, R.string.look_close) { paintBy(null) })
        box.addView(head)
        if (folded) return
        val rows = LinearLayout(screen).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(6), 0, dp(6), dp(8))
        }
        // the largest numbers on top, as on a thermometer; the names from the most frequent one
        val order = p.legend.indices.filter { !p.legend[it].none }.let { if (p.scale != null) it.reversed() else it } + p.legend.indices.filter { p.legend[it].none }
        for (i in order) if (t.counts[i] > 0 || i == look.only) rows.addView(legendRow(i, p.legend[i], t.counts[i]))
        p.scale?.let { s ->
            if (s.count > 1) {
                rows.addView(note(screen.getString(R.string.look_range, number(s.min), number(s.max), number(s.mean))))
                // a sum says something of lengths, areas and volumes, and nothing of a use or a thickness
                if (isBy("measure:length") || isBy("measure:area") || isBy("measure:volume")) rows.addView(note(screen.getString(R.string.look_sum, number(s.sum))))
            }
            rows.addView(CadUi.pill(screen, screen.getString(R.string.look_largest, number(s.max)), CadUi.Look.NORMAL, Glyph(R.drawable.ic_search, R.string.look_largest)) { goTo(s.largest) }
                .apply { layoutParams = pillParams() })
            rows.addView(CadUi.pill(screen, screen.getString(R.string.takeoff_save), CadUi.Look.NORMAL, Glyph(R.drawable.ic_download, R.string.takeoff_save)) { saveTable() }
                .apply { layoutParams = pillParams() })
        }
        box.addView(ScrollView(screen).apply { addView(rows) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f).apply { height = ViewGroup.LayoutParams.WRAP_CONTENT })
    }

    private fun pillParams() = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { setMargins(dp(4), dp(4), dp(4), 0) }

    /** What the colours stand for, in the language that the app has now. */
    private fun title(): String {
        val by = JSONObject(look.paint ?: return "")
        val what = by.optString("color_by")
        val own = by.optString(TITLE)
        val known = when {
            own == LOAD -> R.string.look_c_load
            what == "storey" -> R.string.ifc_f_storey
            what == MATERIAL -> R.string.ifc_layer_material
            what == TYPE -> R.string.prop_type
            what.startsWith(Look.BARS) -> BARS[what.removePrefix(Look.BARS)]?.first
            what == POUR -> R.string.pour_title
            else -> SIZES.firstOrNull { what == "measure:${it.first}" }?.second
        }
        return known?.let { screen.getString(it) } ?: own.ifEmpty { paint?.scale?.title.orEmpty() }.ifEmpty { what.substringAfterLast('.').substringAfterLast(':') }
    }

    private fun legendRow(i: Int, r: LookPaint.Row, count: Int): View {
        val row = LinearLayout(screen).apply {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(32)
            setPadding(dp(6), 0, dp(6), 0)
            isClickable = true
            isFocusable = true
            background = ripple()
            alpha = if (look.only == null || look.only == i) 1f else 0.45f
        }
        row.addView(View(screen).apply {
            background = android.graphics.drawable.GradientDrawable().apply {
                cornerRadius = dp(4).toFloat()
                setColor(0xFF000000.toInt() or r.rgb)
                setStroke(dp(1), 0x66FFFFFF)
            }
        }, LinearLayout.LayoutParams(dp(18), dp(18)).apply { marginEnd = dp(10) })
        val words = if (r.none) "${screen.getString(R.string.look_none)}: ${screen.getString(REST.getValue(look.rest))}" else rowWords(r)
        row.addView(TextView(screen).apply {
            text = words
            textSize = 13f
            maxLines = 2
            ellipsize = android.text.TextUtils.TruncateAt.END
            CadUi.darkText(this)
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(TextView(screen).apply {
            text = AppLanguage.formatNumber(count.toDouble(), 0)
            textSize = 13f
            CadUi.darkText(this, secondary = true)
        })
        row.contentDescription = words
        row.setOnClickListener {
            if (r.none) {
                val all = Look.Rest.entries
                change(look.copy(rest = all[(look.rest.ordinal + 1) % all.size]))
            } else {
                change(look.copy(only = if (look.only == i) null else i))
            }
        }
        return row
    }

    private fun rowWords(r: LookPaint.Row): String = when {
        r.other -> screen.getString(R.string.look_other)
        r.from != null && r.from == r.to -> number(r.from)
        r.from != null && r.to != null -> "${number(r.from)} – ${number(r.to)}"
        r.to != null -> "≤ ${number(r.to)}"
        r.from != null -> "> ${number(r.from)}"
        look.bars -> barWords(r.label)
        isBy(POUR) && !r.none -> pourWords(r.label)
        r.label == "TRUE" -> screen.getString(R.string.look_yes)
        r.label == "FALSE" -> screen.getString(R.string.look_no)
        else -> r.label
    }

    /** A row of the legend of bars: the core says "12 mm", a side of the concrete by a word, a mesh by its class. */
    private fun barWords(label: String): String = when {
        label.endsWith(" mm") -> "Ø" + (label.removeSuffix(" mm").toDoubleOrNull()?.let { number(it) } ?: label)
        label.startsWith("Ifc") -> screen.getString(if (label == "IfcReinforcingMesh") R.string.takeoff_mesh else R.string.takeoff_k_rebar)
        else -> SIDES[label]?.let { screen.getString(it) } ?: label
    }

    /** A pour by its number, an element that is poured in two goes by both, a joint by its name. */
    private fun pourWords(label: String): String = when {
        label == "joint" -> screen.getString(R.string.pour_joints)
        "+" in label -> screen.getString(R.string.pour_legend_two, label)
        else -> screen.getString(R.string.pour_legend, label)
    }

    private fun note(words: String) = TextView(screen).apply {
        text = words
        textSize = 12f
        setPadding(dp(6), dp(4), dp(6), 0)
        CadUi.darkText(this, secondary = true)
    }

    /** The element with this number is selected and looked at from near; only its step keeps its colour, so nothing hides it. */
    private fun goTo(guid: String) {
        val l = host.loaded ?: return
        val e = l.mesh.idOf(guid)?.let { l.mesh.element(it) } ?: return
        reveal(listOf(guid), middle = true)
        paint?.rowOf(e.id)?.let { if (look.only != it) change(look.copy(only = it)) }
        host.select(e.id)
        b.glView.lookAt(e.lo, e.hi)
    }

    /** The numbers on the elements, the largest first: where they would lie over each other, the view leaves the smaller out. */
    private fun showNumbers() {
        val l = host.loaded ?: return
        val p = paint
        val t = table
        val items = ArrayList<OverlayItem>()
        if (look.numbers && p?.scale != null && t != null && !host.lit) {
            val planes = planes()
            l.mesh.elements.asSequence().filter { t.touches(it.id) }
                .mapNotNull { e -> p.numberOf(e.id)?.let { e to it } }
                .map { (e, x) -> DoubleArray(3) { k -> 0.5 * (e.lo[k] + e.hi[k]) } to x }
                .filter { (at, _) -> planes.all { it.depth(at[0], at[1], at[2]) >= 0 } }
                .sortedByDescending { abs(it.second) }.take(MOST_NUMBERS)
                .forEach { (at, x) -> items += OverlayItem.Label(at, number(x), OverlayStyle.NUMBER) }
        }
        val axes = if (axesShown) l.axes else emptyList()
        b.glView.axes = axes
        numbers = GridAxes.marks(axes, host.level) + items
        b.glView.setMarks(numbers + cutMark)
    }

    private val axesShown: Boolean get() = look.axes ?: (host.level != null)

    /** What stands over the model as long as the look is the same: the axes of the building and the numbers. */
    private var numbers: List<OverlayItem> = emptyList()
    private var cutMark: List<OverlayItem> = emptyList()

    private fun saveTable() {
        val l = host.loaded ?: return
        val text = look.paint ?: return
        val t = table ?: return
        val unit = paint?.scale?.let { unitWord(it.unit) }.orEmpty()
        val head = title() + if (unit.isEmpty()) "" else ", $unit"
        host.work {
            val got = CadBridge.call(host.session, JSONObject(text).put("op", "paint").put("names", true).put("max_reply_bytes", 0))
            val made = got.mapCatching { r ->
                val p = LookPaint.parse(r, l.mesh.ids) ?: error(screen.getString(R.string.look_gone))
                fun word(key: String, id: Int) = r.getJSONArray(key).let { if (it.isNull(id - 1)) null else it.getString(id - 1) }
                val heads = listOf(R.string.takeoff_kind, R.string.takeoff_what, R.string.ifc_f_storey).map { screen.getString(it) } +
                    head + screen.getString(R.string.look_step) + "GlobalId"
                val rows = l.mesh.elements.filter { t.signOf(it.id) != LookTable.HIDDEN }
                    .mapNotNull { e -> p.numberOf(e.id)?.let { e.id to it } }.sortedByDescending { it.second }
                    .map { (id, x) ->
                        val kind = l.groups?.kind(id)
                        listOf(
                            Table.Text(kind?.let { groupName(it, l.groups) } ?: word("class", id).orEmpty()), word("name", id)?.let { Table.Text(it) },
                            word("storey", id)?.let { Table.Text(it) }, Table.Number(x, Table.AS_IT_IS), p.rowOf(id)?.let { Table.Text(rowWords(p.legend[it])) },
                            l.mesh.guidOf(id)?.let { Table.Text(it) },
                        )
                    }
                listOf(Table.Sheet(screen.getString(R.string.look_sheet), listOf(22, 34, 18, 16, 14, 26), listOf(heads.map { Table.Text(it, Table.Look.HEAD) }) + rows, 1, filter = true))
            }
            screen.runOnUiThread {
                if (screen.isDestroyed) return@runOnUiThread
                made.onSuccess { host.save(it, "_colors") }.onFailure { host.tell(DrawingEditor.message(it)) }
            }
        }
    }

    // ------------------------------------------------------------------ cuts

    /** The planes that cut the model now, in the frame of the mesh. */
    private fun planes(): List<CutPlane> {
        val l = host.loaded ?: return emptyList()
        return listOfNotNull(host.level?.let(CutPlane::level), look.cut?.moved(l.mesh.centre, -1))
    }

    private fun reach(c: CutPlane): Pair<Double, Double>? {
        val m = host.loaded?.mesh?.takeIf { !it.isEmpty } ?: return null
        val r = CutPlane.reach(c.normal, m.lo, m.hi)
        val by = CutPlane.dot(c.normal, m.centre)
        return r.start + by to r.endInclusive + by
    }

    private fun cut(to: CutPlane?) {
        look = look.copy(cut = to)
        showCut()
        if (open) fill()
    }

    /** The level cut or the free one has moved. [mark]: the place of the free one is outlined for a moment. */
    fun showCut(mark: Boolean = true) {
        val c = look.cut
        val r = c?.let(::reach)
        b.cutBar.visibility = if (c == null || r == null) View.GONE else View.VISIBLE
        // one who walks sees the house whole
        b.glView.setCuts(if (b.glView.walking) emptyList() else planes())
        val m = host.loaded?.mesh
        if (c != null && r != null && m != null) {
            val deep = (r.second - c.at).coerceIn(0.0, r.second - r.first)
            b.cutSeek.progress = (deep / (r.second - r.first).coerceAtLeast(1e-9) * b.cutSeek.max).roundToInt()
            b.cutLabel.text = screen.getString(R.string.look_cut_depth, "${AppLanguage.formatNumber(deep, 2)} ${screen.getString(R.string.scale_unit_m)}")
            if (mark) {
                val line = c.moved(m.centre, -1).outline(m.lo, m.hi)
                cutMark = if (line.isEmpty()) emptyList() else listOf(OverlayItem.Poly(line, OverlayStyle.CUT, closed = true))
                b.glView.removeCallbacks(unmark)
                b.glView.postDelayed(unmark, MARK_MS)
            }
        } else {
            cutMark = emptyList()
        }
        showNumbers()
    }

    private val unmark = Runnable {
        cutMark = emptyList()
        b.glView.setMarks(numbers)
    }

    private fun chooseCut() {
        val names = listOf(R.string.look_cut_wall, R.string.look_cut_along, R.string.look_cut_across) + if (look.cut != null) listOf(R.string.look_cut_off) else emptyList()
        AlertDialog.Builder(screen)
            .setTitle(R.string.look_cut)
            .setAdapter(CadUi.dialogItems(screen, names.map { screen.getString(it) })) { _, i ->
                when (i) {
                    0 -> cutBySurface()
                    1, 2 -> cutTheHouse(across = i == 2)
                    else -> cut(null)
                }
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** The next tap on the model says what the cut is parallel to. */
    private fun cutBySurface() {
        val l = host.loaded ?: return
        asking = true
        host.tell(screen.getString(R.string.look_cut_ask))
        b.glView.askSurface { s ->
            if (host.loaded !== l) {
                stopAsking()
                return@askSurface
            }
            if (s == null) {
                host.tell(screen.getString(R.string.look_cut_none))
                return@askSurface
            }
            stopAsking()
            cutAlong(s.point, s.normal)
        }
    }

    fun stopAsking() {
        asking = false
        b.glView.askSurface(done = null)
        b.bannerText.visibility = View.GONE
    }

    /**
     * A cut parallel to the surface at [point] (in the frame of the mesh) that looks along [normal]: a little behind it, so
     * that the room behind a wall is seen at once. A floor is cut above, at the height of the windows.
     */
    internal fun cutAlong(point: DoubleArray, normal: DoubleArray) {
        val m = host.loaded?.mesh ?: return
        val top = CutPlane.reach(UP, m.lo, m.hi).endInclusive
        val c = when {
            normal[2] > 0.95 && point[2] + ABOVE_FLOOR < top -> CutPlane(UP, point[2] + ABOVE_FLOOR)
            else -> CutPlane(normal, CutPlane.dot(normal, point) - BEHIND)
        }
        val r = CutPlane.reach(c.normal, m.lo, m.hi)
        val room = 0.05 * (r.endInclusive - r.start)
        cut(CutPlane(c.normal, c.at.coerceIn(r.start + room, r.endInclusive)).moved(m.centre, 1))
    }

    /** An upright cut through the middle of the house, along its longer or its shorter side; the side of the eye goes. */
    private fun cutTheHouse(across: Boolean) {
        val l = host.loaded ?: return
        host.work {
            val a = CutPlane.runOf(l.mesh)
            val sides = listOf(doubleArrayOf(cos(a), sin(a), 0.0), doubleArrayOf(-sin(a), cos(a), 0.0))
                .sortedBy { n -> CutPlane.reach(n, l.mesh.lo, l.mesh.hi).let { it.endInclusive - it.start } }
            // the plane that runs along the house looks across it
            val n = if (across) sides[1] else sides[0]
            val r = CutPlane.reach(n, l.mesh.lo, l.mesh.hi)
            val plane = CutPlane(n, 0.5 * (r.start + r.endInclusive))
            screen.runOnUiThread {
                if (screen.isDestroyed || host.loaded !== l) return@runOnUiThread
                b.glView.cameraWorld(l.mesh.centre) { eye ->
                    if (host.loaded !== l) return@cameraWorld
                    val c = plane.moved(l.mesh.centre, 1)
                    cut(if (c.depth(eye.eye[0], eye.eye[1], eye.eye[2]) < 0) c else c.turnedOver())
                }
            }
        }
    }

    private fun askDepth() {
        val c = look.cut ?: return
        val (lo, hi) = reach(c) ?: return
        host.ask(screen.getString(R.string.look_cut_at), listOf(FormField("deep", screen.getString(R.string.look_cut_at), FormField.Kind.NUMBER, EditForm.fmt(((hi - c.at) * 1000).roundToInt() / 1000.0)))) { p ->
            if (p.has("deep")) cut(CutPlane(c.normal, hi - p.getDouble("deep").coerceIn(0.0, hi - lo)))
        }
    }

    // ------------------------------------------------------------------ the panel

    fun fill() {
        val sc = panel
        val l = host.loaded
        sc.removeAllViews()
        if (l == null) return
        val one = selectedGuid() != null
        sc.newGroup()
        if (l.kind == "ifc" && l.groups != null && !l.mesh.isEmpty) sc.addView(pill(R.string.find_title, R.drawable.ic_search, R.string.tip_find) { host.find() })
        if (l.kind == "ifc" && !l.mesh.isEmpty) sc.addView(pill(R.string.walk_title, R.drawable.ic_walk, R.string.tip_walk) { host.walk() })
        if (look.hides) sc.addView(pill(R.string.look_all, R.drawable.ic_eye, R.string.tip_look_all, CadUi.Look.PRIMARY) { showAll() })
        if (one) {
            sc.addView(pill(R.string.look_hide_one, R.drawable.ic_eye_off, R.string.tip_look_hide_one) { hideOne() })
            sc.addView(pill(R.string.look_only_one, R.drawable.ic_search, R.string.tip_look_only_one) { onlyOne() })
        }
        if (look.hides) sc.addView(pill(R.string.look_invert, R.drawable.ic_invert, R.string.tip_look_invert) { invert() })
        val g = l.groups
        if (g != null && g.storeys.count { it.count > 0 } > 1) {
            sc.addView(caption(R.string.look_storeys))
            for (r in g.storeys) if (r.count > 0) {
                sc.addView(groupRow(r, g, r.key in look.storeys, { change(look.copy(storeys = look.storeys.flip(r.key))) }) { only(g.onlyStorey(look, r.key)) })
            }
        }
        if (l.mesh.hasBars) fillBars(sc)
        if (l.kind == "ifc" && !l.mesh.isEmpty) fillColours(sc)
        if (!l.mesh.isEmpty) {
            if (l.axes.isNotEmpty()) {
                sc.addView(pill(R.string.look_axes, R.drawable.ic_axes, R.string.tip_look_axes, if (axesShown) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { change(look.copy(axes = !axesShown)) })
            }
            sc.addView(caption(R.string.look_cut))
            sc.newGroup()
            sc.addView(pill(R.string.look_cut_wall, R.drawable.ic_i_wall, R.string.tip_look_cut_wall) { cutBySurface() })
            sc.addView(pill(R.string.look_cut_along, R.drawable.ic_cut_free, R.string.tip_look_cut_along) { cutTheHouse(across = false) })
            sc.addView(pill(R.string.look_cut_across, R.drawable.ic_cut_free, R.string.tip_look_cut_across) { cutTheHouse(across = true) })
            look.cut?.let { c ->
                sc.addView(pill(R.string.look_cut_flip, R.drawable.ic_swap, R.string.tip_look_cut_flip) { cut(c.turnedOver()) })
                sc.addView(pill(R.string.look_cut_off, R.drawable.ic_close, R.string.tip_look_cut_off) { cut(null) })
            }
        }
        if (g != null && g.kinds.count { it.count > 0 } > 1) {
            sc.addView(caption(if (g.layers) R.string.look_layers else R.string.look_kinds))
            for (r in g.kinds) if (r.count > 0) {
                sc.addView(groupRow(r, g, r.key in look.kinds, { change(look.copy(kinds = look.kinds.flip(r.key))) }) { only(g.onlyKind(look, r.key)) })
            }
        }
    }

    /** Only these bars keep their colours, the others are a shadow; null: all of them again. */
    fun among(guids: Set<String>?) {
        if (look.among != guids) change(look.copy(among = guids))
    }

    /** The same, and when the bars have no colours yet they get them. */
    fun onlyBars(guids: Set<String>) {
        if (look.bars && !host.lit) among(guids) else paintBy(look.paint?.takeIf { look.bars }?.let(::JSONObject) ?: by(Look.BARS + "face"), guids)
    }

    /** [guid] is chosen: when it is none of those that keep their colours, all of them have them again. */
    fun wake(guid: String) {
        if (look.among?.contains(guid) == false) among(null)
    }

    /** The model in the colours that a request asks for; null: in its usual ones. */
    fun wear(colours: JSONObject?) = paintBy(colours)

    /** The model in colours by [what], with the legend. */
    fun colour(what: String) = paintBy(by(what))

    /** The bars in colours, the concrete round them a shadow. */
    private fun fillBars(sc: SideColumn) {
        sc.addView(caption(R.string.bars_title))
        sc.newGroup()
        val now = look.paint?.let { JSONObject(it).optString("color_by") }
        for ((what, words) in BARS) {
            val on = now == Look.BARS + what
            sc.addView(pill(words.first, words.second, R.string.bars_tip, if (on) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { paintBy(if (on) null else by(Look.BARS + what)) })
        }
    }

    private fun fillColours(sc: SideColumn) {
        sc.addView(caption(R.string.look_colour))
        sc.newGroup()
        val now = look.paint?.let { JSONObject(it).optString("color_by") }
        fun on(yes: Boolean) = if (yes) CadUi.Look.PRIMARY else CadUi.Look.NORMAL
        val load = options?.takeIf { it.first === host.loaded }?.second?.firstOrNull { it.optBoolean("use_of_strength") }
        load?.let { p ->
            val path = "property:${p.getString("path")}"
            sc.addView(pill(R.string.look_c_load, R.drawable.ic_i_beam, R.string.tip_look_c_load, on(now == path)) { paintBy(byProperty(p)) })
        }
        sc.addView(pill(R.string.look_c_usual, R.drawable.ic_palette, R.string.tip_look_c_usual, on(now == null)) { paintBy(null) })
        sc.addView(pill(R.string.look_c_storey, R.drawable.ic_i_storey, R.string.tip_look_c_storey, on(now == "storey")) { paintBy(by("storey")) })
        sc.addView(pill(R.string.look_c_material, R.drawable.ic_layers, R.string.tip_look_c_material, on(now == MATERIAL)) { paintBy(by(MATERIAL)) })
        sc.addView(pill(R.string.look_c_type, R.drawable.ic_i_classes, R.string.tip_look_c_type, on(now == TYPE)) { paintBy(by(TYPE)) })
        if (now == POUR || host.loaded?.mesh?.hasBars == true) sc.addView(pill(R.string.pour_title, R.drawable.ic_i_pour, R.string.tip_pour_paint, on(now == POUR)) { paintBy(if (now == POUR) null else by(POUR)) })
        sc.addView(pill(R.string.look_c_size, R.drawable.ic_ruler, R.string.tip_look_c_size, on(now?.startsWith("measure:") == true)) { chooseSize() })
        val own = now?.startsWith("property:") == true && now != MATERIAL && now != TYPE && now != load?.let { "property:${it.getString("path")}" }
        sc.addView(pill(R.string.look_c_property, R.drawable.ic_search, R.string.tip_look_c_property, on(own)) { chooseProperty() })
        sc.addView(pill(R.string.look_c_file, R.drawable.ic_doc, R.string.tip_look_c_file, on(now == "model")) { paintBy(by("model")) })
        // whether the model has the numbers of a calculation is asked once, when the panel is there already
        if (options?.first !== host.loaded) withOptions { all -> if (open && all.any { it.optBoolean("use_of_strength") }) fill() }
    }

    private fun Set<String>.flip(key: String) = if (key in this) this - key else this + key

    fun groupName(r: LookGroups.Row, g: LookGroups?): String = when {
        r.key == LookGroups.NOWHERE -> screen.getString(R.string.look_no_storey)
        g?.layers == true || r.elevation != null -> r.name.ifBlank { "—" }
        // rooms' boundaries are of the same class, and those are not on the screen
        r.cls == "IfcVirtualElement" -> screen.getString(R.string.pour_joints)
        r.cls != null -> "${screen.getString(R.string.takeoff_k_other)}: ${r.cls.removePrefix("Ifc")}"
        else -> Takeoff.KINDS[r.name]?.let { screen.getString(it) } ?: r.name.ifBlank { "—" }
    }

    /** A storey, a kind or a layer: the eye switches it, "Only" hides the others (and shows them again). */
    private fun groupRow(r: LookGroups.Row, g: LookGroups, off: Boolean, flip: () -> Unit, only: () -> Unit): View {
        val name = groupName(r, g)
        val row = LinearLayout(screen).apply {
            gravity = Gravity.CENTER_VERTICAL
            background = androidx.core.content.ContextCompat.getDrawable(screen, R.drawable.bg_list_row)
            setPadding(dp(2), 0, dp(6), 0)
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(5) }
            isClickable = true
            setOnClickListener { flip() }
            contentDescription = screen.getString(R.string.look_shown_of, name)
        }
        row.addView(ImageView(screen).apply {
            setImageResource(if (off) R.drawable.ic_eye_off else R.drawable.ic_eye)
            setColorFilter(screen.getColor(if (off) R.color.panelTextSecondary else R.color.accent))
            scaleType = ImageView.ScaleType.CENTER
        }, LinearLayout.LayoutParams(dp(42), dp(42)))
        row.addView(TextView(screen).apply {
            text = name
            textSize = 13f
            maxLines = 2
            ellipsize = android.text.TextUtils.TruncateAt.END
            CadUi.darkText(this, secondary = off)
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(TextView(screen).apply {
            text = AppLanguage.formatNumber(r.count.toDouble(), 0)
            textSize = 12f
            setPadding(dp(6), 0, dp(8), 0)
            CadUi.darkText(this, secondary = true)
        })
        row.addView(CadUi.pill(screen, screen.getString(R.string.look_only)) { only() }.apply {
            contentDescription = screen.getString(R.string.look_only_of, name)
            CadUi.tip(this, contentDescription.toString())
        })
        return row
    }

    // ------------------------------------------------------------------ small things

    private fun dp(v: Int) = CadUi.dp(screen, v)

    private fun pill(@StringRes label: Int, @DrawableRes icon: Int, @StringRes tip: Int, look: CadUi.Look = CadUi.Look.NORMAL, act: () -> Unit) =
        CadUi.pill(screen, screen.getString(label), look, Glyph(icon, tip), act)

    private fun caption(@StringRes words: Int) = TextView(screen).apply {
        setText(words)
        textSize = 13f
        setTextColor(screen.getColor(R.color.accent))
        setPadding(dp(4), dp(8), 0, dp(4))
    }

    private fun ripple() = android.util.TypedValue().let { v ->
        screen.theme.resolveAttribute(android.R.attr.selectableItemBackground, v, true)
        androidx.core.content.ContextCompat.getDrawable(screen, v.resourceId)
    }

    private fun icon(@DrawableRes drawing: Int, @StringRes words: Int, lit: Boolean = false, act: () -> Unit) = ImageView(screen).apply {
        setImageResource(drawing)
        setColorFilter(screen.getColor(if (lit) R.color.accent else R.color.panelTextPrimary))
        scaleType = ImageView.ScaleType.CENTER
        contentDescription = screen.getString(words)
        CadUi.tip(this, contentDescription.toString())
        background = ripple()
        isClickable = true
        isFocusable = true
        setOnClickListener { act() }
        layoutParams = LinearLayout.LayoutParams(dp(38), dp(40))
    }

    /** The units of the core in the words of the app; one of a file stays as it is. */
    private fun unitWord(unit: String): String {
        val metre = screen.getString(R.string.scale_unit_m)
        return when (unit) {
            "m" -> metre
            "m²" -> screen.getString(R.string.unit_squared, metre)
            "m³" -> screen.getString(R.string.unit_cubed, metre)
            else -> unit
        }
    }

    /** No more digits than a number of its size needs; [plain]: as it is typed into a box. */
    private fun number(x: Double, plain: Boolean = false): String {
        val decimals = when {
            plain -> 6
            abs(x) >= 1000 -> 0
            abs(x) >= 100 -> 1
            abs(x) >= 1 -> 2
            abs(x) >= 0.01 || x == 0.0 -> 3
            else -> 6
        }
        return if (plain) EditForm.fmt(java.math.BigDecimal(x).setScale(decimals, java.math.RoundingMode.HALF_UP).toDouble()) else AppLanguage.formatNumber(x, decimals, minDecimals = 0)
    }

    companion object {
        private const val MATERIAL = "property:materials.Name"
        private const val TYPE = "property:type.Name"
        private const val POUR = "pour"

        /** The name of the property in [Look.paint], for the head of the legend; the core does not read it. */
        private const val TITLE = "title"
        private const val LOAD = "*load"

        private val SIZES = listOf(
            "thickness" to R.string.q_thickness, "length" to R.string.q_length, "area" to R.string.q_area, "volume" to R.string.q_volume,
            "width" to R.string.look_m_width, "height" to R.string.q_height, "diameter" to R.string.look_m_diameter,
        )
        private val BARS = mapOf(
            "diameter" to (R.string.bars_diameter to R.drawable.ic_i_rebar), "position" to (R.string.bars_position to R.drawable.ic_numbers),
            "steel" to (R.string.takeoff_steel_grade to R.drawable.ic_layers), "face" to (R.string.bars_face to R.drawable.ic_i_slab),
        )
        private val SIDES = mapOf(
            "lower" to R.string.bars_lower, "upper" to R.string.bars_upper, "level" to R.string.bars_level, "upright" to R.string.bars_upright, "ties" to R.string.bars_ties,
        )
        private val REST = mapOf(Look.Rest.PALE to R.string.look_rest_pale, Look.Rest.HIDDEN to R.string.look_rest_hidden, Look.Rest.SHOWN to R.string.look_rest_shown)

        private val UP = doubleArrayOf(0.0, 0.0, 1.0)

        /** So far above a floor a plan is cut. */
        private const val ABOVE_FLOOR = 1.2

        /** So far behind a touched surface the cut begins. */
        private const val BEHIND = 1.0
        private const val MOST_NUMBERS = 400
        private const val MARK_MS = 1500L
    }
}
