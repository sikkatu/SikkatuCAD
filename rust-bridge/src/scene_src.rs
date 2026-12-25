// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Source metadata carried explicitly through the whole collision/expansion
//! pipeline. Per spec 5.1 + review item 2: HANDLE and GUID of the *original*
//! DXF entity survive every explosion step; did-use the handle of an exploded
//! entity is unacceptable since `EntityType::explode()` resets it to
//! `Handle::NULL` via `inherit_common()`.
#[derive(Debug, Clone)]
pub struct SrcMeta {
    /// Handle of the original source entity as uppercase hex (no `0x`),
    /// matching DXF group-5. For INSERT descendants the `WalkCtx` joins
    /// "<insert>/<descendant>" before calling back in.
    pub h: String,
    /// First `XDataValue::String("guid:<GUID>")` from the source's SKT XDATA
    /// record, or `None` when no valid GUID exists.
    pub g: Option<String>,
    /// Original DXF type tag of the composite's outermost entity
    /// (LWPOLYLINE, DIMENSION, INSERT, ...).
    pub ty: String,
}

impl SrcMeta {
    /// Quick constructor used only for trivial source types the caller has
    /// not yet built (e.g. top-level `build_scene` before splitting).
    pub fn of(e: &acadrust::entities::EntityType) -> Self {
        use super::scene_build::guid_from_xdata;
        SrcMeta {
            h: super::scene_emit::entity_handle(e),
            g: guid_from_xdata(e),
            ty: super::scene_emit::type_tag(e),
        }
    }
}

/// Per-thread emission state: the 2,000,000 primitive limit spans the
/// *entire* recursive walk (review item 3) and is checked at every emitted
/// primitive, not just at model-space iteration boundaries. Also tracks the
/// block reference expansion path for INSERT cycle detection (review
/// item 5).
pub struct EmitCtx {
    pub prims_emitted: usize,
    pub truncated: bool,
    pub limit: usize,
    /// Names of block records currently being expanded, outermost first.
    pub block_path: Vec<String>,
    /// Line segments of hatch patterns drawn so far; past `HATCH_SEGMENTS` a hatch keeps its outline and a light fill.
    pub hatch_segments: usize,
    /// Things worth a warning in the scene: (type, handle).
    pub notes: Vec<(String, String)>,
    /// The order that the objects of blocks are drawn in, once it was asked for.
    pub(crate) orders: Option<crate::scene_more::Orders>,
    /// The primitives that came from other drawings, which are finished, and the layers of those.
    pub(crate) done: Vec<std::ops::Range<usize>>,
    pub(crate) layers: Vec<crate::scene::LayerInfo>,
}

/// Pattern segments for all hatches of one drawing.
pub const HATCH_SEGMENTS: usize = 400_000;

impl EmitCtx {
    pub fn new() -> Self {
        EmitCtx {
            prims_emitted: 0,
            truncated: false,
            limit: 2_000_000,
            block_path: Vec::new(),
            hatch_segments: 0,
            notes: Vec::new(),
            orders: None,
            done: Vec::new(),
            layers: Vec::new(),
        }
    }
    /// Account for `n` freshly produced prims, clipping to the remaining room.
/// Returns how many of the `n` may actually be emitted. Once the 2,000,000
/// cap is hit, `truncated` latches on and further admissions return 0 so the
/// recursive walk can stop immediately (review item 3).
pub fn admit(&mut self, n: usize) -> usize {
    if self.truncated {
        return 0;
    }
    let room = self.limit - self.prims_emitted;
    if n >= room {
        self.prims_emitted = self.limit;
        self.truncated = true;
        room
    } else {
        self.prims_emitted += n;
        n
    }
}
    /// Push a block name onto the expansion path, returning `false` when the
    /// name already appears in the current chain (cycle).
    pub fn enter_block(&mut self, name: &str) -> bool {
        if self.block_path.iter().any(|b| b == name) {
            return false;
        }
        self.block_path.push(name.to_string());
        true
    }
    pub fn leave_block(&mut self) {
        self.block_path.pop();
    }
}

impl Default for EmitCtx {
    fn default() -> Self {
        Self::new()
    }
}