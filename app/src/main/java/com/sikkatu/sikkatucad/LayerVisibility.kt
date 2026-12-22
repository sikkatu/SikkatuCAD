// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * Which layers of the drawing are not drawn. Two things decide it and are kept apart: what the file says (a layer that
 * is off or frozen), and what the person switched in the panel "View" to see less or more, which is no edit of the
 * drawing. An edit, made here or by an agent, brings the part of the file up to date and leaves the person's choice.
 *
 * Plain Kotlin, tested on the JVM.
 */
class LayerVisibility {
    /** The layers that are off or frozen in the drawing as it is now. */
    private var file: Set<String> = emptySet()

    /** What the person chose, by layer: drawn (true) or not. A layer that is not here follows the file. */
    private val chosen = HashMap<String, Boolean>()

    /** The names of the layers that are not drawn. */
    val hidden: Set<String>
        get() = file.filterTo(HashSet()) { chosen[it] != true }.apply { chosen.forEach { (name, on) -> if (!on) add(name) } }

    /** Another drawing is open: it shows what its file shows. [off] are its layers that are off or frozen. */
    fun reset(off: Collection<String>) {
        file = off.toSet()
        chosen.clear()
    }

    /**
     * The same drawing after a change. A layer that the change itself turned on, off, frozen or thawed follows it: that is
     * newer than what the person chose before. Every other layer stays as it was on the screen.
     */
    fun update(off: Collection<String>) {
        val now = off.toSet()
        for (name in file + now) if ((name in file) != (name in now)) chosen.remove(name)
        file = now
    }

    /** The person's choice for one layer. */
    fun choose(layer: String, drawn: Boolean) {
        chosen[layer] = drawn
    }

    /** "All on" and "All off": the choice for [layers] and for whatever the file hides. */
    fun chooseAll(layers: Collection<String>, drawn: Boolean) {
        for (name in layers + file) chosen[name] = drawn
    }
}
