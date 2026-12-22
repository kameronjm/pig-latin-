//! Acceptance suite for highlighted elements that others hide, through the session and the MCP
//! tools (v0.5.0, docs/ARCHITECTURE.md, plumb-core).

use plumb_core::{Image, PlumbTools, RenderSpec, Session};
use plumb_gen::{generate, GenOptions};
use plumb_mcp::{Content, ToolHandler};
use serde_json::json;

fn session() -> Session {
    let (text, _) = generate(&GenOptions::default());
    Session::from_bytes(text.as_bytes()).expect("the generated model")
}

/// The share of pixels that are clearly red: the highlight colour, pure or mixed with a dimmed
/// one. (Ducts are orange, so green and blue must be about the same.)
fn red_share(image: &Image) -> f64 {
    let red = image
        .pixels
        .chunks_exact(3)
        .filter(|p| i32::from(p[0]) - i32::from(p[1]) > 50 && p[1].abs_diff(p[2]) < 25)
        .count();
    red as f64 / f64::from(image.width * image.height)
}

#[test]
fn a_duct_inside_the_building_can_be_seen() {
    let mut session = session();
    // The duct on the lowest storey: walls, slabs and two more storeys hide it.
    let duct = session
        .index()
        .elements()
        .iter()
        .find(|e| e.name.as_deref() == Some("Duct L1-1"))
        .expect("a duct")
        .id;
    for view in ["iso", "top", "front", "right"] {
        let spec = |dim: Option<bool>| RenderSpec {
            view: Some(view.to_string()),
            highlight: vec![format!("#{duct}")],
            focus: vec![format!("#{duct}")],
            dim_others: dim,
            ..RenderSpec::default()
        };
        let shown = red_share(&session.render(&spec(None)).expect("render"));
        assert!(shown > 0.002, "{view}: {shown}");
        let hidden = red_share(&session.render(&spec(Some(false))).expect("render"));
        assert!(hidden < shown / 10.0, "{view}: {hidden} and {shown}");
    }
}

#[test]
fn the_preview_of_an_edit_is_that_picture() {
    let mut own = session();
    let duct = own
        .index()
        .elements()
        .iter()
        .find(|e| e.name.as_deref() == Some("Duct L1-1"))
        .expect("a duct")
        .id;
    let image = own
        .render(&RenderSpec {
            highlight: vec![format!("#{duct}")],
            focus: vec![format!("#{duct}")],
            ..RenderSpec::default()
        })
        .expect("render");
    assert!(red_share(&image) > 0.002);
    let mut tools = PlumbTools::new(session());
    let reply = tools.call(
        "edit",
        json!({"ops": [{"op": "set_name", "id": duct, "value": "Renamed"}]}),
    );
    assert!(!reply.is_error);
    let Content::Image { data_base64, .. } = &reply.content[1] else {
        panic!("no preview");
    };
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD
        .decode(data_base64)
        .expect("base64");
    assert_eq!(png, image.to_png());
}
