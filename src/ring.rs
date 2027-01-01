//! Customisable 8-slot radial (ring) menu — the wheel opened by right-clicking / long-pressing
//! a Puck or a Lagoon button (and by a pen side button mapped to right-click).
//!
//! Every slot binds one command id ([`RING_CMDS`]) and one icon id ([`RING_ICONS`]); the layout
//! mirrors the original preference tab 「首选项 ▸ 环形菜单」: an 8-position layout selector, an
//! icon palette and the command list. Bindings are persisted in `settings.json`.

use serde::{Deserialize, Serialize};

/// One slot of the ring: command id + icon id (both strings so user settings stay forward
/// compatible when the built-in tables grow).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RingSlot {
    pub cmd: String,
    pub icon: String,
}

impl Default for RingSlot {
    fn default() -> Self {
        Self { cmd: "none".into(), icon: "none".into() }
    }
}

/// Icon palette (id, glyph, display name). Glyphs are single characters so they render with the
/// bundled fonts and also work as previews in the settings window.
pub struct RingIcon {
    pub id: &'static str,
    pub glyph: &'static str,
    pub name: &'static str,
}

pub const RING_ICONS: &[RingIcon] = &[
    RingIcon { id: "none", glyph: "·", name: "无" },
    RingIcon { id: "ruler", glyph: "╱", name: "标尺" },
    RingIcon { id: "ellipse", glyph: "◯", name: "椭圆参考线" },
    RingIcon { id: "layers", glyph: "▤", name: "图层" },
    RingIcon { id: "sym_x", glyph: "⇅", name: "X 对称" },
    RingIcon { id: "sym_y", glyph: "⇄", name: "Y 对称" },
    RingIcon { id: "actual", glyph: "1:1", name: "实际大小" },
    RingIcon { id: "nav", glyph: "✥", name: "缩放/旋转/移动" },
    RingIcon { id: "fit", glyph: "⤢", name: "适合窗口" },
    RingIcon { id: "undo", glyph: "↶", name: "撤销" },
    RingIcon { id: "redo", glyph: "↷", name: "重做" },
    RingIcon { id: "save", glyph: "⤓", name: "保存" },
    RingIcon { id: "export", glyph: "⇩", name: "导出" },
    RingIcon { id: "image", glyph: "▣", name: "添加图像" },
    RingIcon { id: "newdoc", glyph: "⊞", name: "新建画布" },
    RingIcon { id: "brush", glyph: "✎", name: "画笔" },
    RingIcon { id: "library", glyph: "▦", name: "画笔库" },
    RingIcon { id: "color", glyph: "◑", name: "颜色" },
    RingIcon { id: "gradient", glyph: "◨", name: "渐变" },
    RingIcon { id: "prefs", glyph: "⚙", name: "首选项" },
    RingIcon { id: "hideui", glyph: "◐", name: "隐藏界面" },
    RingIcon { id: "fullscreen", glyph: "⛶", name: "全屏" },
    RingIcon { id: "rot_l", glyph: "↺", name: "画布左旋" },
    RingIcon { id: "rot_r", glyph: "↻", name: "画布右旋" },
    RingIcon { id: "zoomin", glyph: "⊕", name: "放大" },
    RingIcon { id: "zoomout", glyph: "⊖", name: "缩小" },
    RingIcon { id: "copy", glyph: "⧉", name: "复制" },
    RingIcon { id: "cut", glyph: "✂", name: "剪切" },
    RingIcon { id: "paste", glyph: "⎘", name: "粘贴" },
    RingIcon { id: "clear", glyph: "⌫", name: "清除" },
    RingIcon { id: "select", glyph: "▭", name: "全选" },
    RingIcon { id: "deselect", glyph: "▢", name: "取消选择" },
    RingIcon { id: "flip_h", glyph: "⇋", name: "水平翻转" },
    RingIcon { id: "flip_v", glyph: "⇵", name: "垂直翻转" },
    RingIcon { id: "move", glyph: "✥", name: "移动变形" },
    RingIcon { id: "lasso", glyph: "◌", name: "柳叶笔" },
    RingIcon { id: "bucket", glyph: "◧", name: "油漆桶" },
    RingIcon { id: "text", glyph: "T", name: "文字" },
];

/// Command definition (id, label, shortcut hint, group, default icon).
pub struct RingCmdDef {
    pub id: &'static str,
    pub label: &'static str,
    pub key: &'static str,
    pub group: &'static str,
    pub icon: &'static str,
}

pub const RING_GROUPS: &[&str] = &["文件", "编辑", "视图", "工具", "窗口"];

pub const RING_CMDS: &[RingCmdDef] = &[
    // ---- 文件 ----
    RingCmdDef { id: "save", label: "保存", key: "Ctrl+S", group: "文件", icon: "save" },
    RingCmdDef { id: "save_as", label: "保存为项目…", key: "", group: "文件", icon: "save" },
    RingCmdDef { id: "export_png", label: "导出 PNG…", key: "Ctrl+Shift+S", group: "文件", icon: "export" },
    RingCmdDef { id: "export_tiff", label: "导出 TIFF…", key: "", group: "文件", icon: "export" },
    RingCmdDef { id: "open_image", label: "添加图像…", key: "", group: "文件", icon: "image" },
    RingCmdDef { id: "open_project", label: "打开项目…", key: "", group: "文件", icon: "image" },
    RingCmdDef { id: "new_doc", label: "新建画布（自定义大小 / 分辨率）…", key: "", group: "文件", icon: "newdoc" },
    // ---- 编辑 ----
    RingCmdDef { id: "undo", label: "撤销", key: "Ctrl+Z", group: "编辑", icon: "undo" },
    RingCmdDef { id: "redo", label: "重做", key: "Ctrl+Y", group: "编辑", icon: "redo" },
    RingCmdDef { id: "cut", label: "剪切", key: "Ctrl+X", group: "编辑", icon: "cut" },
    RingCmdDef { id: "copy", label: "复制", key: "Ctrl+C", group: "编辑", icon: "copy" },
    RingCmdDef { id: "copy_merged", label: "复制合并层", key: "Ctrl+Shift+C", group: "编辑", icon: "copy" },
    RingCmdDef { id: "paste", label: "粘贴", key: "Ctrl+V", group: "编辑", icon: "paste" },
    RingCmdDef { id: "clear", label: "清除", key: "Del", group: "编辑", icon: "clear" },
    RingCmdDef { id: "select_all", label: "全选", key: "Ctrl+A", group: "编辑", icon: "select" },
    RingCmdDef { id: "deselect", label: "取消选择", key: "Ctrl+D", group: "编辑", icon: "deselect" },
    RingCmdDef { id: "invert_sel", label: "反选", key: "Ctrl+Shift+I", group: "编辑", icon: "deselect" },
    RingCmdDef { id: "flip_h", label: "水平翻转图像", key: "", group: "编辑", icon: "flip_h" },
    RingCmdDef { id: "flip_v", label: "垂直翻转图像", key: "", group: "编辑", icon: "flip_v" },
    RingCmdDef { id: "rot_cw", label: "图像顺时针旋转 90°", key: "", group: "编辑", icon: "rot_r" },
    RingCmdDef { id: "rot_ccw", label: "图像逆时针旋转 90°", key: "", group: "编辑", icon: "rot_l" },
    // ---- 视图 ----
    RingCmdDef { id: "fit", label: "适合窗口", key: "Ctrl+0", group: "视图", icon: "fit" },
    RingCmdDef { id: "actual", label: "实际大小", key: "Ctrl+Alt+0", group: "视图", icon: "actual" },
    RingCmdDef { id: "zoom_in", label: "放大", key: "", group: "视图", icon: "zoomin" },
    RingCmdDef { id: "zoom_out", label: "缩小", key: "", group: "视图", icon: "zoomout" },
    RingCmdDef { id: "rot_left", label: "画布左旋", key: "9", group: "视图", icon: "rot_l" },
    RingCmdDef { id: "rot_right", label: "画布右旋", key: "0", group: "视图", icon: "rot_r" },
    RingCmdDef { id: "hide_ui", label: "隐藏界面", key: "T", group: "视图", icon: "hideui" },
    RingCmdDef { id: "fullscreen", label: "全屏", key: "Ctrl+Alt+J", group: "视图", icon: "fullscreen" },
    RingCmdDef { id: "ruler", label: "标尺参考线", key: "R", group: "视图", icon: "ruler" },
    RingCmdDef { id: "ellipse", label: "椭圆参考线", key: "E", group: "视图", icon: "ellipse" },
    RingCmdDef { id: "layers", label: "图层面板", key: "", group: "视图", icon: "layers" },
    RingCmdDef { id: "sym_x", label: "X 对称（上下）", key: "X", group: "视图", icon: "sym_x" },
    RingCmdDef { id: "sym_y", label: "Y 对称（左右）", key: "Y", group: "视图", icon: "sym_y" },
    RingCmdDef { id: "sym_off", label: "关闭对称", key: "", group: "视图", icon: "sym_x" },
    RingCmdDef { id: "nav_puck", label: "缩放 / 旋转 / 移动画布导航盘", key: "空格键", group: "视图", icon: "nav" },
    // ---- 工具 ----
    RingCmdDef { id: "tool_brush", label: "画笔", key: "B", group: "工具", icon: "brush" },
    RingCmdDef { id: "tool_eraser", label: "橡皮擦", key: "", group: "工具", icon: "clear" },
    RingCmdDef { id: "tool_lasso_fill", label: "柳叶笔（套索填充）", key: "K", group: "工具", icon: "lasso" },
    RingCmdDef { id: "tool_bucket", label: "油漆桶", key: "", group: "工具", icon: "bucket" },
    RingCmdDef { id: "tool_transform", label: "移动变形工具", key: "", group: "工具", icon: "move" },
    RingCmdDef { id: "tool_gradient", label: "渐变", key: "", group: "工具", icon: "gradient" },
    RingCmdDef { id: "tool_text", label: "文字", key: "", group: "工具", icon: "text" },
    // ---- 窗口 ----
    RingCmdDef { id: "brush_picker", label: "画笔选择（简洁）", key: "", group: "窗口", icon: "brush" },
    RingCmdDef { id: "brush_library", label: "画笔调制 / 画笔库", key: "", group: "窗口", icon: "library" },
    RingCmdDef { id: "color_editor", label: "颜色编辑器", key: "", group: "窗口", icon: "color" },
    RingCmdDef { id: "gradient_editor", label: "渐变设置", key: "", group: "窗口", icon: "gradient" },
    RingCmdDef { id: "prefs", label: "首选项", key: "Ctrl+,", group: "窗口", icon: "prefs" },
    RingCmdDef { id: "none", label: "（空）", key: "", group: "窗口", icon: "none" },
];

/// The factory ring layout (matches the original 8-slot wheel).
pub fn default_ring_slots() -> Vec<RingSlot> {
    let mk = |cmd: &str, icon: &str| RingSlot { cmd: cmd.into(), icon: icon.into() };
    vec![
        mk("ruler", "ruler"),
        mk("ellipse", "ellipse"),
        mk("layers", "layers"),
        mk("sym_x", "sym_x"),
        mk("sym_y", "sym_y"),
        mk("actual", "actual"),
        mk("nav_puck", "nav"),
        mk("fit", "fit"),
    ]
}

/// Force a slot list to exactly 8 valid entries (unknown commands / icons fall back to `none`).
pub fn normalize_ring_slots(mut v: Vec<RingSlot>) -> Vec<RingSlot> {
    v.truncate(8);
    while v.len() < 8 {
        v.push(RingSlot::default());
    }
    for s in v.iter_mut() {
        if cmd_def(&s.cmd).is_none() {
            s.cmd = "none".into();
        }
        if !RING_ICONS.iter().any(|i| i.id == s.icon) {
            s.icon = cmd_def(&s.cmd).map(|c| c.icon).unwrap_or("none").to_string();
        }
    }
    v
}

pub fn cmd_def(id: &str) -> Option<&'static RingCmdDef> {
    RING_CMDS.iter().find(|c| c.id == id)
}

pub fn icon_of(id: &str) -> &'static RingIcon {
    RING_ICONS.iter().find(|i| i.id == id).unwrap_or(&RING_ICONS[0])
}

/// Glyph shown on a slot (falls back to the command's default icon, then to a bullet).
pub fn slot_glyph(slot: &RingSlot) -> &'static str {
    if slot.icon != "none" && !slot.icon.is_empty() {
        return icon_of(&slot.icon).glyph;
    }
    cmd_def(&slot.cmd).map(|c| icon_of(c.icon).glyph).unwrap_or("·")
}

/// Label + shortcut hint shown under the wheel when a slot is hovered.
pub fn slot_label(slot: &RingSlot) -> String {
    match cmd_def(&slot.cmd) {
        Some(c) if !c.key.is_empty() => format!("{}（{}）", c.label, c.key),
        Some(c) => c.label.to_string(),
        None => "空".to_string(),
    }
}

/// Short label for the settings layout boxes.
pub fn slot_short(slot: &RingSlot) -> &'static str {
    match cmd_def(&slot.cmd) {
        Some(c) => c.label,
        None => "空",
    }
}

#[cfg(test)]
mod ring_tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn default_ring_has_eight_valid_slots() {
        let slots = default_ring_slots();
        assert_eq!(slots.len(), 8);
        for s in &slots {
            assert!(cmd_def(&s.cmd).is_some(), "unknown cmd {}", s.cmd);
            assert!(RING_ICONS.iter().any(|i| i.id == s.icon), "unknown icon {}", s.icon);
        }
        // default order matches the original wheel: ruler, ellipse, layers, sym X, sym Y, 1:1, nav, fit
        assert_eq!(slots[0].cmd, "ruler");
        assert_eq!(slots[6].cmd, "nav_puck");
        assert_eq!(slots[7].cmd, "fit");
    }

    #[test]
    fn normalize_repairs_bad_slots_and_length() {
        let v = vec![
            RingSlot { cmd: "undo".into(), icon: "bogus".into() },
            RingSlot { cmd: "does_not_exist".into(), icon: "undo".into() },
        ];
        let out = normalize_ring_slots(v);
        assert_eq!(out.len(), 8);
        assert_eq!(out[0].cmd, "undo");
        assert_eq!(out[0].icon, "undo", "invalid icon falls back to the command default");
        assert_eq!(out[1].cmd, "none");
        assert_eq!(out[2].cmd, "none");
    }

    #[test]
    fn settings_roundtrip_keeps_custom_ring() {
        let mut s = Settings::default();
        s.ring_slots[0] = RingSlot { cmd: "undo".into(), icon: "redo".into() };
        let back = crate::settings::roundtrip_for_test(&s);
        assert_eq!(back.ring_slots.len(), 8);
        assert_eq!(back.ring_slots[0].cmd, "undo");
        assert_eq!(back.ring_slots[0].icon, "redo");
    }
}
