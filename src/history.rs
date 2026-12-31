//! Undo / redo history.
//! Pixel edits store only the changed rectangle; structural edits store a snapshot of the document.

use crate::doc::Document;

pub enum UndoEntry {
    Pixels {
        layer: usize,
        rect: (usize, usize, usize, usize), // x0,y0,x1,y1 exclusive
        data: Vec<u8>,                      // RGBA bytes of the rect (the *other* state)
        redo: bool,                         // true when this entry lives on the redo stack
    },
    Snapshot {
        other: Box<Document>,
    },
}

pub struct History {
    pub undo: Vec<UndoEntry>,
    pub redo: Vec<UndoEntry>,
    pub limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: 32,
        }
    }
}

impl History {
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn push(&mut self, e: UndoEntry) {
        self.undo.push(e);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn push_snapshot(&mut self, before: Document) {
        self.push(UndoEntry::Snapshot { other: Box::new(before) });
    }

    pub fn push_pixels(&mut self, layer: usize, rect: (usize, usize, usize, usize), before: Vec<u8>) {
        self.push(UndoEntry::Pixels { layer, rect, data: before, redo: false });
    }

    /// Record a pixel edit by comparing the layer's earlier copy with the current state.
    /// A successful record also flags the document as modified (drives autosave and the title).
    pub fn record_layer_change(&mut self, layer_index: usize, before_full: &[u8], doc: &mut Document) -> bool {
        let w = doc.width;
        let h = doc.height;
        match doc.layers.get(layer_index) {
            Some(l) => {
                if let Some(rect) = changed_bbox(before_full, &l.px, w, h) {
                    let data = extract_rect(before_full, w, rect);
                    self.push_pixels(layer_index, rect, data);
                    doc.modified = true;
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        match self.undo.pop() {
            Some(mut e) => {
                self.apply(&mut e, doc);
                self.redo.push(e);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        match self.redo.pop() {
            Some(mut e) => {
                self.apply(&mut e, doc);
                self.undo.push(e);
                true
            }
            None => false,
        }
    }

    fn apply(&self, e: &mut UndoEntry, doc: &mut Document) {
        match e {
            UndoEntry::Pixels { layer, rect, data, .. } => {
                let need = doc.pixel_len();
                let w = doc.width;
                if let Some(l) = doc.layers.get_mut(*layer) {
                    if l.px.len() != need {
                        return;
                    }
                    let (x0, y0, x1, y1) = *rect;
                    let rw = x1 - x0;
                    let mut i = 0;
                    for y in y0..y1 {
                        let s = (y * w + x0) * 4;
                        let n = rw * 4;
                        if s + n <= l.px.len() && i + n <= data.len() {
                            let cur = &l.px[s..s + n];
                            let tmp: Vec<u8> = cur.to_vec();
                            l.px[s..s + n].copy_from_slice(&data[i..i + n]);
                            data[i..i + n].copy_from_slice(&tmp);
                        }
                        i += n;
                    }
                    doc.modified = true;
                }
            }
            UndoEntry::Snapshot { other } => {
                std::mem::swap(doc, other.as_mut());
            }
        }
    }
}

pub fn changed_bbox(before: &[u8], after: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let mut x0 = usize::MAX;
    let mut y0 = usize::MAX;
    let mut x1 = 0usize;
    let mut y1 = 0usize;
    if before.len() != after.len() {
        return Some((0, 0, w, h));
    }
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            let i = row + x * 4;
            if before[i..i + 4] != after[i..i + 4] {
                if x < x0 {
                    x0 = x;
                }
                if x + 1 > x1 {
                    x1 = x + 1;
                }
                if y < y0 {
                    y0 = y;
                }
                if y + 1 > y1 {
                    y1 = y + 1;
                }
            }
        }
    }
    if x0 == usize::MAX {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}

pub fn extract_rect(full: &[u8], w: usize, rect: (usize, usize, usize, usize)) -> Vec<u8> {
    let (x0, y0, x1, y1) = rect;
    let rw = x1 - x0;
    let mut out = Vec::with_capacity(rw * (y1 - y0) * 4);
    for y in y0..y1 {
        let s = (y * w + x0) * 4;
        out.extend_from_slice(&full[s..s + rw * 4]);
    }
    out
}
