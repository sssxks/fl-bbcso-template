//! Encoder for FL Studio `Control Surface` panels (`Surface`, `Volume`, and `Delay` tabs).

#![forbid(unsafe_code)]

use crate::tlv::{push_chunk, push_utf16_chunk};

/// Specification for a single vertical slider + label column on a `Control Surface` panel.
#[derive(Clone, Debug)]
pub struct SurfaceSliderSpec {
    /// Parameter & automation name exposed to Patcher (e.g. `"Dynamics (CC1)"`, `"1: Violins 1"`).
    pub param_name: String,
    /// Short caption rendered beneath the fader (`<= 12` chars, e.g. `"Dynamics"`, `"Vln 1"`).
    pub caption: String,
    /// Optional secondary badge rendered above the fader (e.g. `"-210ms"`, `"CC 1"`).
    pub top_badge: String,
    /// Initial normalized value `[0.0, 1.0]`.
    pub value: f32,
    /// Default normalized value `[0.0, 1.0]` restored on Alt+Click / Middle-Click.
    pub default_value: f32,
    ///BGR24 fill color (`0x00BBGGRR` as signed `i32` in Delphi `TColor`).
    pub fill_color_bgr: i32,
}

/// Encodes a complete `Control Surface` `tag=5005` binary state with a dark rounded card background
/// and `sliders.len()` evenly spaced vertical vector sliders + top/bottom `TQuickLabel` captions.
pub fn encode_control_surface_state(sliders: &[SurfaceSliderSpec]) -> Vec<u8> {
    let col_w = 66.0f32;
    let pad_x = 24.0f32;
    let surface_w = ((sliders.len().max(2) as f32) * col_w + pad_x * 2.0).round() as u32;
    let surface_h = 320u32;

    let mut out = Vec::with_capacity(1024 + sliders.len() * 2600);
    // Control Surface stream version = 1
    out.extend_from_slice(&1u32.to_le_bytes());

    // tag = 2000: 64-byte header (`next_ctrl_id` at 0..4)
    let mut hdr2000 = [0u8; 64];
    let total_controls = (1 + sliders.len() * 3) as u32;
    hdr2000[0..4].copy_from_slice(&(total_controls + 16).to_le_bytes());
    push_chunk(&mut out, 2000, &hdr2000);

    // tag = 2002: Surface dimensions `(width: u32, height: u32)`
    let mut dim = [0u8; 8];
    dim[0..4].copy_from_slice(&surface_w.to_le_bytes());
    dim[4..8].copy_from_slice(&surface_h.to_le_bytes());
    push_chunk(&mut out, 2002, &dim);

    // tag = 2003: Grid/Edit mode (`0` = locked live performance mode! `2` = edit mode; `0` means sliders drag immediately!)
    push_chunk(&mut out, 2003, &0u32.to_le_bytes());

    // Background rounded bevel card (`kind = 5`)
    let wf = surface_w as f32;
    let hf = surface_h as f32;
    append_bevel(
        &mut out,
        wf * 0.5,
        hf * 0.5,
        wf - 12.0,
        hf - 12.0,
        0x0024_201E, // Deep charcoal card
    );

    // Emit each slider (`kind = 2`, `param_id = idx`) + top badge (`kind = 6`) + bottom caption (`kind = 6`)
    for (idx, sl) in sliders.iter().enumerate() {
        let cx = pad_x + (idx as f32 + 0.5) * col_w;
        append_slider(&mut out, idx as u32, cx, 158.0, 34.0, 210.0, sl);
        if !sl.top_badge.is_empty() {
            append_label(
                &mut out,
                cx,
                34.0,
                col_w - 4.0,
                18.0,
                &sl.top_badge,
                0x00B8_A89A,
                8,
            );
        }
        append_label(
            &mut out,
            cx,
            284.0,
            col_w - 2.0,
            22.0,
            &sl.caption,
            0x00F2_ECE6,
            9,
        );
    }

    out
}

fn push_rect_2104(buf: &mut Vec<u8>, cx: f32, cy: f32, w: f32, h: f32) {
    let mut r = [0u8; 16];
    r[0..4].copy_from_slice(&cx.to_le_bytes());
    r[4..8].copy_from_slice(&cy.to_le_bytes());
    r[8..12].copy_from_slice(&w.to_le_bytes());
    r[12..16].copy_from_slice(&h.to_le_bytes());
    push_chunk(buf, 2104, &r);
}

fn append_bevel(buf: &mut Vec<u8>, cx: f32, cy: f32, w: f32, h: f32, color: i32) {
    let mut hdr = [0u8; 32];
    hdr[0..4].copy_from_slice(&5u32.to_le_bytes());
    push_chunk(buf, 2100, &hdr);
    push_chunk(buf, 2103, &[]);
    push_rect_2104(buf, cx, cy, w, h);
    let dfm2105 = format!(
        "control TVectorBevel\r\n  Color = {color}\r\n  Style = VB_PlainRoundedGradient\r\nend\r\n"
    );
    let dfm2106 = format!("control TVectorBevel\r\n  Color = {color}\r\nend\r\n");
    let dfm2107 = "control TVectorBevel\r\nend\r\n";
    push_utf16_chunk(buf, 2105, &dfm2105);
    push_utf16_chunk(buf, 2106, &dfm2106);
    push_utf16_chunk(buf, 2107, dfm2107);
    push_chunk(buf, 2101, &[]);
}

fn append_slider(
    buf: &mut Vec<u8>,
    param_id: u32,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    spec: &SurfaceSliderSpec,
) {
    let mut hdr = [0u8; 32];
    hdr[0..4].copy_from_slice(&2u32.to_le_bytes());
    push_chunk(buf, 2100, &hdr);
    push_utf16_chunk(buf, 2103, &spec.param_name);
    push_rect_2104(buf, cx, cy, w, h);

    let val = spec.value.clamp(0.0, 1.0);
    let def = spec.default_value.clamp(0.0, 1.0);
    let mut p2102 = [0u8; 12];
    p2102[0..4].copy_from_slice(&val.to_le_bytes());
    p2102[4..8].copy_from_slice(&def.to_le_bytes());
    p2102[8..12].copy_from_slice(&param_id.to_le_bytes());
    push_chunk(buf, 2102, &p2102);

    let int_val = ((val * 65536.0).round() as i32).clamp(0, 65536);
    let int_def = ((def * 65536.0).round() as i32).clamp(0, 65536);
    let fill = spec.fill_color_bgr;

    let dfm2105 = format!(
        concat!(
            "control TVectorSlider\r\n",
            "  PauseStepStyle = VSPS_Dot\r\n",
            "  RulerStyle = VSRU_InterFillIn\r\n",
            "  RailStyle = VSR_Gauge\r\n",
            "  HandleStyle = VSH_Flat\r\n",
            "  PointerStyle = VSP_Opening2\r\n",
            "  HandlePinch = 0\r\n",
            "  HandleMiddle = 1\r\n",
            "  HandleCornerSize = 2\r\n",
            "  HandleCornerAspect = 0\r\n",
            "  HandleBorder = 0\r\n",
            "  RailSize = 16\r\n",
            "  RailPressedSize = 16\r\n",
            "  HandleSize = 10\r\n",
            "  HandleSizeAspect = 0\r\n",
            "  RulerPan = 0\r\n",
            "  FillColor = {fill}\r\n",
            "  FillPressedColor = 16777215\r\n",
            "  HandleColor = 13551815\r\n",
            "  HandlePressedColor = 16777215\r\n",
            "  ShadowSize = 0\r\n",
            "  RailColor = 1183758\r\n",
            "  RailOutline = 1.5\r\n",
            "  VectorOptions = [vwFillRail]\r\n",
            "  Min = 0\r\n",
            "  Max = 65536\r\n",
            "  RulerBigSteps = 5\r\n",
            "  RulerSmallSteps = 4\r\n",
            "  Orientation = trVertical\r\n",
            "  Value = {int_val}\r\n",
            "  DefaultValue = {int_def}\r\n",
            "  MoveSpeed = 2730\r\n",
            "end\r\n",
        ),
        fill = fill,
        int_val = int_val,
        int_def = int_def,
    );
    let dfm2106 = format!(
        concat!(
            "control TVectorSlider\r\n",
            "  FillColor = {fill}\r\n",
            "  FillPressedColor = 16777215\r\n",
            "  HandleColor = 13551815\r\n",
            "  HandlePressedColor = 16777215\r\n",
            "  RailColor = 1183758\r\n",
            "end\r\n",
        ),
        fill = fill,
    );
    let dfm2107 = format!(
        concat!(
            "control TVectorSlider\r\n",
            "  Min = 0\r\n",
            "  Max = 65536\r\n",
            "  DefaultValue = {int_def}\r\n",
            "  MoveSpeed = 2730\r\n",
            "  RulerBigSteps = 5\r\n",
            "  RulerSmallSteps = 4\r\n",
            "  Orientation = trVertical\r\n",
            "end\r\n",
        ),
        int_def = int_def,
    );

    push_utf16_chunk(buf, 2105, &dfm2105);
    push_utf16_chunk(buf, 2106, &dfm2106);
    push_utf16_chunk(buf, 2107, &dfm2107);
    push_chunk(buf, 2101, &[]);
}

#[allow(clippy::too_many_arguments)]
fn append_label(
    buf: &mut Vec<u8>,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    caption: &str,
    font_color: i32,
    font_height: u32,
) {
    let mut hdr = [0u8; 32];
    hdr[0..4].copy_from_slice(&6u32.to_le_bytes());
    push_chunk(buf, 2100, &hdr);
    push_chunk(buf, 2103, &[]);
    push_rect_2104(buf, cx, cy, w, h);

    // Quote caption in Delphi single-quotes if it contains spaces or symbols
    let escaped = caption.replace('\'', "''");
    let dfm2105 = format!(
        concat!(
            "control TQuickLabel\r\n",
            "  Color = 2367524\r\n",
            "  Style = QL_Square\r\n",
            "  QuickFont.Color = {fc}\r\n",
            "  QuickFont.Name = 'P_Normal'\r\n",
            "  QuickFont.Height = {fh}\r\n",
            "  Options = [loVCenter,loTransparent,loNoFlicker,loNoClicks,loNoMoveUp,loHCenter]\r\n",
            "  Caption = '{cap}'\r\n",
            "end\r\n",
        ),
        fc = font_color,
        fh = font_height,
        cap = escaped,
    );
    let dfm2106 = format!(
        "control TQuickLabel\r\n  QuickFont.Color = {font_color}\r\n  Color = 2367524\r\nend\r\n"
    );
    let dfm2107 = format!(
        "control TQuickLabel\r\n  Caption = '{escaped}'\r\n  QuickFont.Height = {font_height}\r\nend\r\n"
    );

    push_utf16_chunk(buf, 2105, &dfm2105);
    push_utf16_chunk(buf, 2106, &dfm2106);
    push_utf16_chunk(buf, 2107, &dfm2107);
    push_chunk(buf, 2101, &[]);
}
