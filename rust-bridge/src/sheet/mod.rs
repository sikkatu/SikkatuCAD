// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Sheets: what every drawing that the program makes has in common.
//!
//! * [`check`]: what is wrong with a finished sheet.
//! * [`form`]: the frame and the title block, by the file of the forms.
//! * [`memory`]: what a sheet remembers, and how it is brought up to date with the work of a person in it.
//! * [`own`]: the title block of one's own organisation.
//! * [`pen`]: a drawing in millimetres of the building with letters of the size that they have on paper.
//! * [`place`]: where words, views and tables go so that nothing lies on anything.
//! * [`concrete`]: the working drawings of reinforced concrete: which elements stand on which sheet.
//! * [`embeds`]: what is cast into the concrete: where it is marked and listed, and the drawing of a plate.
//! * [`forms`]: the formwork: plans and sections of the concrete itself.
//! * [`links`]: what leads from one sheet to another and to the model.
//! * [`nodes`]: details of where elements meet.
//! * [`ready`]: sheets that another program has made, taken into a set.
//! * [`scheme`]: where the elements stand, with their marks.
//! * [`set`]: the sheets of a set, their numbers and the general data.
//! * [`steel`]: an element with its bars.
//! * [`table`]: tables, and how they go on over several sheets.

pub(crate) mod check;
pub(crate) mod concrete;
pub(crate) mod embeds;
pub(crate) mod form;
pub(crate) mod forms;
pub(crate) mod links;
pub(crate) mod memory;
pub(crate) mod nodes;
pub(crate) mod own;
pub(crate) mod pen;
pub(crate) mod place;
pub(crate) mod ready;
pub(crate) mod scheme;
pub(crate) mod set;
pub(crate) mod steel;
pub(crate) mod table;
