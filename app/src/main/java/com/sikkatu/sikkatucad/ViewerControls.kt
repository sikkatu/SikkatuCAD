// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * Which buttons of the 3D viewer work right now.
 *
 * The view buttons (fit, picture for the agent, frame rate) need something on the screen. The edit of an IFC model
 * does not: a new model made by `new_ifc` holds only the project, the building and the storeys, and its first element
 * comes from the edit panel. So "no geometry" turns off the view buttons and leaves "Edit" on.
 *
 * @property view fit, fit all, picture for the agent, frame rate.
 * @property edit the edit panel of an IFC model.
 * @property texts the names and text properties of the model (the storeys of an empty model have names as well).
 */
internal data class ViewerControls(val view: Boolean, val edit: Boolean, val texts: Boolean) {
    companion object {
        /**
         * @param idle nothing runs (no load, no edit, no picture under way).
         * @param hasGeometry the model on the screen has at least one meshed element.
         * @param editable the model is an IFC model with its edit session attached.
         */
        fun of(idle: Boolean, hasGeometry: Boolean, editable: Boolean): ViewerControls {
            val view = idle && hasGeometry
            val edit = idle && editable
            return ViewerControls(view = view, edit = edit, texts = view || edit)
        }
    }
}
