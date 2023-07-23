//! Small geometry + number-formatting helpers shared by the writers.

/// Format a millimetre value the way KiCad does: fixed decimals, no trailing
/// `-0`, trimmed. KiCad tolerates plain decimals; we keep 6 places then trim.
pub fn mm(v: f64) -> String {
    // Guard against negative zero which is ugly and occasionally rejected.
    let v = if v == 0.0 { 0.0 } else { v };
    let mut s = format!("{v:.6}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// Given an arc's two endpoints and its EAGLE `curve` (signed included angle in
/// degrees), return the midpoint of the arc — what KiCad's `fp_arc`/`arc` want.
///
/// EAGLE draws the arc from (x1,y1) to (x2,y2) sweeping `curve` degrees
/// counter-clockwise for positive values. We locate the centre on the chord's
/// perpendicular bisector, then rotate the start point about it by half the
/// sweep. This stays well-defined even for a 180° (semicircle) arc, where the
/// centre coincides with the chord midpoint.
pub fn arc_midpoint(x1: f64, y1: f64, x2: f64, y2: f64, curve_deg: f64) -> (f64, f64) {
    let theta = curve_deg.to_radians();
    let mx = (x1 + x2) / 2.0;
    let my = (y1 + y2) / 2.0;
    let dx = x2 - x1;
    let dy = y2 - y1;
    let chord = (dx * dx + dy * dy).sqrt();
    if chord < 1e-9 || theta.abs() < 1e-9 {
        return (mx, my);
    }
    // Perpendicular (to the chord) unit vector.
    let (nx, ny) = (-dy / chord, dx / chord);
    // Signed distance from chord midpoint to the arc centre.
    let a = (chord / 2.0) / (theta / 2.0).tan();
    let cx = mx + a * nx;
    let cy = my + a * ny;
    // Rotate the start point about the centre by half the swept angle.
    let (rx, ry) = rotate(x1 - cx, y1 - cy, theta.to_degrees() / 2.0);
    (cx + rx, cy + ry)
}

/// Rotate point (x,y) about the origin by `deg` degrees (CCW).
pub fn rotate(x: f64, y: f64, deg: f64) -> (f64, f64) {
    let a = deg.to_radians();
    let (s, c) = a.sin_cos();
    (x * c - y * s, x * s + y * c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn semicircle_ccw() {
        // (1,0) -> (-1,0) sweeping +180 CCW passes through (0,1).
        let (mx, my) = arc_midpoint(1.0, 0.0, -1.0, 0.0, 180.0);
        assert!(close(mx, 0.0) && close(my, 1.0), "got ({mx},{my})");
    }

    #[test]
    fn quarter_ccw() {
        // (1,0) -> (0,1) sweeping +90 CCW passes through (0.7071,0.7071).
        let (mx, my) = arc_midpoint(1.0, 0.0, 0.0, 1.0, 90.0);
        let s = 0.5f64.sqrt();
        assert!(close(mx, s) && close(my, s), "got ({mx},{my})");
    }

    #[test]
    fn quarter_cw_bulges_inward() {
        // Same endpoints, -90 sweep -> midpoint near the origin side.
        let (mx, my) = arc_midpoint(1.0, 0.0, 0.0, 1.0, -90.0);
        assert!(mx < 0.5 && my < 0.5 && mx > 0.0 && my > 0.0, "got ({mx},{my})");
    }

    #[test]
    fn mm_trims() {
        assert_eq!(mm(1.500000), "1.5");
        assert_eq!(mm(-0.0), "0");
        assert_eq!(mm(2.0), "2");
    }
}
