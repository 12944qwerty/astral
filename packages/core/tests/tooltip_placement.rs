use astral_core::render::tooltip::{self, AstralTooltipRect};

const ANCHOR: AstralTooltipRect = AstralTooltipRect {
    x: 180.0,
    y: 400.0,
    width: 40.0,
    height: 20.0,
};

#[test]
fn sits_centered_above_the_anchor() {
    let placed = tooltip::place(ANCHOR, 100.0, 40.0, 390.0, 47.0);
    assert!(!placed.below);
    assert_eq!(placed.x, 150.0);
    assert_eq!(placed.y, 400.0 - 48.0 - 3.0);
    assert_eq!(placed.arrow_x, 50.0);
}

#[test]
fn drops_below_when_the_top_is_too_close() {
    let near_top = AstralTooltipRect { y: 60.0, ..ANCHOR };
    let placed = tooltip::place(near_top, 100.0, 40.0, 390.0, 47.0);
    assert!(placed.below);
    assert_eq!(placed.y, 83.0);
}

#[test]
fn clamps_to_the_screen_edge_and_keeps_the_arrow_on_the_anchor() {
    let at_edge = AstralTooltipRect { x: 370.0, ..ANCHOR };
    let placed = tooltip::place(at_edge, 100.0, 40.0, 390.0, 47.0);
    assert_eq!(placed.x, 282.0);
    assert_eq!(placed.arrow_x, 84.0);
}
