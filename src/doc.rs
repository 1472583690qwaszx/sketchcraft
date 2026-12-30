//! Document model: layers, blend modes and region compositing.
//! Pixels are stored as straight (non-premultiplied) RGBA8, row-major.

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Add,
    LinearBurn,
}

impl BlendMode {
    pub const ALL: [BlendMode; 14] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Add,
        BlendMode::LinearBurn,
    ];
    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::HardLight => "Hard Light",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Add => "Add (Linear Dodge)",
            BlendMode::LinearBurn => "Linear Burn",
        }
    }
    #[inline]
    pub fn channel(self, cs: f32, cd: f32) -> f32 {
        match self {
            BlendMode::Normal => cs,
            BlendMode::Add => (cs + cd).min(1.0),
            BlendMode::Multiply => cs * cd,
            BlendMode::Screen => 1.0 - (1.0 - cs) * (1.0 - cd),
            BlendMode::Overlay => {
                if cd <= 0.5 {
                    2.0 * cs * cd
                } else {
                    1.0 - 2.0 * (1.0 - cs) * (1.0 - cd)
                }
            }
            BlendMode::Darken => cs.min(cd),
            BlendMode::Lighten => cs.max(cd),
            BlendMode::ColorDodge => {
                if cs <= 0.0 {
                    0.0
                } else if cd >= 1.0 {
                    1.0
                } else {
                    (cd / (1.0 - cs)).min(1.0)
                }
            }
            BlendMode::ColorBurn => {
                if cs >= 1.0 {
                    1.0
                } else if cd <= 0.0 {
                    0.0
                } else {
                    1.0 - ((1.0 - cd) / cs).min(1.0)
                }
            }
            BlendMode::HardLight => {
                if cs <= 0.5 {
                    2.0 * cs * cd
                } else {
                    1.0 - 2.0 * (1.0 - cs) * (1.0 - cd)
                }
            }
            BlendMode::SoftLight => {
                if cs <= 0.5 {
                    cd - (1.0 - 2.0 * cs) * cd * (1.0 - cd)
                } else {
                    let d = if cd <= 0.25 {
                        ((16.0 * cd - 12.0) * cd + 4.0) * cd
                    } else {
                        cd.sqrt()
                    };
                    cd + (2.0 * cs - 1.0) * (d - cd)
                }
            }
            BlendMode::Difference => (cd - cs).abs(),
            BlendMode::Exclusion => cd + cs - 2.0 * cs * cd,
            BlendMode::LinearBurn => (cs + cd - 1.0).max(0.0),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LayerMeta {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub locked: bool,
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub locked: bool,
    /// RGBA8 straight, row-major, width*height*4.
    pub px: Vec<u8>,
}

impl Layer {
    pub fn new(name: &str, w: usize, h: usize) -> Self {
        Self {
            name: name.to_string(),
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            locked: false,
            px: vec![0; w * h * 4],
        }
    }
    pub fn filled(name: &str, w: usize, h: usize, rgba: [u8; 4]) -> Self {
        let mut l = Self::new(name, w, h);
        for p in l.px.chunks_exact_mut(4) {
            p.copy_from_slice(&rgba);
        }
        l
    }
    pub fn meta(&self) -> LayerMeta {
        LayerMeta {
            name: self.name.clone(),
            visible: self.visible,
            opacity: self.opacity,
            blend: self.blend,
            locked: self.locked,
        }
    }
    #[inline]
    pub fn index(&self, x: usize, y: usize, w: usize) -> usize {
        (y * w + x) * 4
    }
}

#[derive(Clone)]
pub struct Document {
    pub width: usize,
    pub height: usize,
    pub layers: Vec<Layer>,
    /// Index into `layers` (0 = bottom).
    pub active: usize,
    pub name: String,
    pub file: Option<std::path::PathBuf>,
    pub modified: bool,
}

impl Document {
    pub fn new(name: &str, width: usize, height: usize) -> Self {
        let bg = Layer::filled("Background", width, height, [255, 255, 255, 255]);
        let layer = Layer::new("Layer 1", width, height);
        Self {
            width,
            height,
            layers: vec![bg, layer],
            active: 1,
            name: name.to_string(),
            file: None,
            modified: false,
        }
    }

    #[inline]
    pub fn pixel_len(&self) -> usize {
        self.width * self.height * 4
    }

    /// Reallocate every layer after a canvas size change, mapping old pixels by (ox, oy).
    pub fn resize_canvas(&mut self, new_w: usize, new_h: usize, ox: i64, oy: i64) {
        for l in &mut self.layers {
            let mut px = vec![0u8; new_w * new_h * 4];
            for y in 0..self.height {
                let ny = y as i64 + oy;
                if ny < 0 || ny >= new_h as i64 {
                    continue;
                }
                for x in 0..self.width {
                    let nx = x as i64 + ox;
                    if nx < 0 || nx >= new_w as i64 {
                        continue;
                    }
                    let s = (y * self.width + x) * 4;
                    let d = (ny as usize * new_w + nx as usize) * 4;
                    px[d..d + 4].copy_from_slice(&l.px[s..s + 4]);
                }
            }
            l.px = px;
        }
        self.width = new_w;
        self.height = new_h;
        self.modified = true;
    }

    pub fn crop(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let x = x.min(self.width.saturating_sub(1));
        let y = y.min(self.height.saturating_sub(1));
        let w = w.clamp(1, self.width - x);
        let h = h.clamp(1, self.height - y);
        for l in &mut self.layers {
            let mut px = vec![0u8; w * h * 4];
            for row in 0..h {
                let s = ((y + row) * self.width + x) * 4;
                let d = row * w * 4;
                px[d..d + w * 4].copy_from_slice(&l.px[s..s + w * 4]);
            }
            l.px = px;
        }
        self.width = w;
        self.height = h;
        self.modified = true;
    }

    pub fn insert_layer(&mut self, index: usize, layer: Layer) {
        let i = index.min(self.layers.len());
        self.layers.insert(i, layer);
        self.active = i;
        self.modified = true;
    }

    pub fn active_layer(&self) -> Option<&Layer> {
        self.layers.get(self.active)
    }
    pub fn active_layer_mut(&mut self) -> Option<&mut Layer> {
        let a = self.active;
        self.layers.get_mut(a)
    }

    pub fn merge_down(&mut self) -> bool {
        if self.active == 0 || self.active >= self.layers.len() {
            return false;
        }
        let top_i = self.active;
        let bot_i = top_i - 1;
        let w = self.width;
        let h = self.height;
        let top = self.layers[top_i].clone();
        let bot = &mut self.layers[bot_i];
        if top.visible {
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    let (sr, sg, sb, sa) = (top.px[i] as f32 / 255.0, top.px[i + 1] as f32 / 255.0, top.px[i + 2] as f32 / 255.0, top.px[i + 3] as f32 / 255.0 * top.opacity);
                    if sa <= 0.0 {
                        continue;
                    }
                    let (dr, dg, db, da) = (bot.px[i] as f32 / 255.0, bot.px[i + 1] as f32 / 255.0, bot.px[i + 2] as f32 / 255.0, bot.px[i + 3] as f32 / 255.0);
                    let br = top.blend.channel(sr, dr);
                    let bg = top.blend.channel(sg, dg);
                    let bb = top.blend.channel(sb, db);
                    let oa = sa + da * (1.0 - sa);
                    if oa <= 0.0 {
                        continue;
                    }
                    let or = ((1.0 - da) * sa * sr + (1.0 - sa) * da * dr + sa * da * br) / oa;
                    let og = ((1.0 - da) * sa * sg + (1.0 - sa) * da * dg + sa * da * bg) / oa;
                    let ob = ((1.0 - da) * sa * sb + (1.0 - sa) * da * db + sa * da * bb) / oa;
                    bot.px[i] = (or.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    bot.px[i + 1] = (og.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    bot.px[i + 2] = (ob.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    bot.px[i + 3] = (oa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
        self.layers.remove(top_i);
        self.active = bot_i;
        self.modified = true;
        true
    }

    /// Composite every layer over transparent inside the given rect (inclusive x0,y0, exclusive x1,y1)
    /// into `out` which is a full-size RGBA buffer.
    pub fn composite_rect(&self, x0: usize, y0: usize, x1: usize, y1: usize, out: &mut [u8]) {
        let x1 = x1.min(self.width);
        let y1 = y1.min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.width;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w + x) * 4;
                // dst starts transparent
                let mut dr = 0.0f32;
                let mut dg = 0.0f32;
                let mut db = 0.0f32;
                let mut da = 0.0f32;
                for l in &self.layers {
                    if !l.visible || l.opacity <= 0.0 {
                        continue;
                    }
                    let sa = l.px[i + 3] as f32 / 255.0 * l.opacity;
                    if sa <= 0.0 {
                        continue;
                    }
                    let sr = l.px[i] as f32 / 255.0;
                    let sg = l.px[i + 1] as f32 / 255.0;
                    let sb = l.px[i + 2] as f32 / 255.0;
                    if l.blend == BlendMode::Normal && da <= 0.0 {
                        dr = sr;
                        dg = sg;
                        db = sb;
                        da = sa;
                        continue;
                    }
                    let br = l.blend.channel(sr, dr);
                    let bg = l.blend.channel(sg, dg);
                    let bb = l.blend.channel(sb, db);
                    let oa = sa + da * (1.0 - sa);
                    if oa <= 0.0 {
                        continue;
                    }
                    dr = ((1.0 - da) * sa * sr + (1.0 - sa) * da * dr + sa * da * br) / oa;
                    dg = ((1.0 - da) * sa * sg + (1.0 - sa) * da * dg + sa * da * bg) / oa;
                    db = ((1.0 - da) * sa * sb + (1.0 - sa) * da * db + sa * da * bb) / oa;
                    da = oa;
                }
                out[i] = (dr.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                out[i + 1] = (dg.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                out[i + 2] = (db.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                out[i + 3] = (da.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }

    pub fn composite_all(&self, out: &mut Vec<u8>) {
        out.resize(self.pixel_len(), 0);
        self.composite_rect(0, 0, self.width, self.height, out);
    }

    /// Flatten all visible layers into one opaque/transparent layer.
    pub fn flatten(&mut self) {
        let mut out = Vec::new();
        self.composite_all(&mut out);
        let mut l = Layer::new("Flattened", self.width, self.height);
        l.px = out;
        self.layers = vec![l];
        self.active = 0;
        self.modified = true;
    }

    pub fn snapshot_meta(&self) -> DocMeta {
        DocMeta {
            width: self.width,
            height: self.height,
            active: self.active,
            name: self.name.clone(),
            layers: self.layers.iter().map(|l| l.meta()).collect(),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DocMeta {
    pub width: usize,
    pub height: usize,
    pub active: usize,
    pub name: String,
    pub layers: Vec<LayerMeta>,
}
