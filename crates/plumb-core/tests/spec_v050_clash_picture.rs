//! Acceptance tests for the picture of a clash (v0.5.0, docs/ARCHITECTURE.md, plumb-core "Session
//! semantics", `render(spec)`, `clash`) and for framing a room.

use plumb_core::{CoreError, Image, PlumbTools, RenderSpec, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::json;

/// Boxes as (id, type, lowest corner, size), all with their own shape, and extra lines.
fn model(boxes: &[(u32, &str, [f64; 3], [f64; 3])], extra: &str) -> Session {
    let mut s = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    for &(id, ty, at, size) in boxes {
        let place = if ty == "IFCSPACE" {
            "'Room',.ELEMENT.,.INTERNAL.,$"
        } else {
            "$,$"
        };
        s += &format!(
            "#{a}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n#{b}=IFCAXIS2PLACEMENT3D(#{a},$,$);\n\
             #{c}=IFCLOCALPLACEMENT($,#{b});\n#{d}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},{:?});\n\
             #{e}=IFCDIRECTION((0.,0.,1.));\n#{f}=IFCEXTRUDEDAREASOLID(#{d},$,#{e},{:?});\n\
             #{g}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{f}));\n\
             #{h}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{g}));\n\
             #{id}={ty}('00000000000000000{id:05}',$,'E{id}',$,$,#{c},#{h},{place});\n",
            at[0] + size[0] / 2.0,
            at[1] + size[1] / 2.0,
            at[2],
            size[0],
            size[1],
            size[2],
            a = id + 1,
            b = id + 2,
            c = id + 3,
            d = id + 4,
            e = id + 5,
            f = id + 6,
            g = id + 7,
            h = id + 8,
        );
    }
    s += extra;
    s += "ENDSEC;\nEND-ISO-10303-21;\n";
    Session::from_bytes(s.as_bytes()).expect("the model opens")
}

/// A duct of 40 m along x and a beam of 6 m along y that it goes through at (20, 3, 5), under a
/// slab over everything; a wall that stands 30 m away; a slab-like covering 0.5 m above the beam.
fn site() -> Session {
    model(
        &[
            (100, "IFCDUCTSEGMENT", [0.0, 2.8, 4.8], [40.0, 0.4, 0.4]),
            (200, "IFCBEAM", [19.9, 0.0, 4.7], [0.2, 6.0, 0.6]),
            (300, "IFCSLAB", [-10.0, -10.0, 8.0], [60.0, 26.0, 0.3]),
            (400, "IFCWALL", [70.0, 0.0, 0.0], [1.0, 1.0, 3.0]),
            (500, "IFCCOVERING", [19.0, 2.0, 5.8], [2.0, 2.0, 0.1]),
        ],
        "",
    )
}

fn spec(view: &str, a: &str, b: &str) -> RenderSpec {
    RenderSpec {
        view: Some(view.into()),
        width: Some(300),
        height: Some(300),
        clash: Some([a.into(), b.into()]),
        ..RenderSpec::default()
    }
}

/// The columns and rows of the pixels that `pick` takes, as (first column, last, first row, last).
fn extent(image: &Image, pick: impl Fn(&[u8]) -> bool) -> Option<(u32, u32, u32, u32)> {
    let mut out: Option<(u32, u32, u32, u32)> = None;
    for (i, p) in image.pixels.chunks_exact(3).enumerate() {
        if pick(p) {
            let (x, y) = (i as u32 % image.width, i as u32 / image.width);
            let e = out.get_or_insert((x, x, y, y));
            *e = (e.0.min(x), e.1.max(x), e.2.min(y), e.3.max(y));
        }
    }
    out
}

fn is_red(p: &[u8]) -> bool {
    i32::from(p[0]) - i32::from(p[1]) > 40 && i32::from(p[0]) - i32::from(p[2]) > 40
}

fn is_blue(p: &[u8]) -> bool {
    i32::from(p[2]) - i32::from(p[0]) > 40 && p[2] > p[1]
}

#[test]
fn the_first_is_red_and_the_second_blue_where_they_meet() {
    let mut session = site();
    // From above, through the slab. The common box is 0.2 by 0.4 by 0.4 m at (20, 3), and there
    // is 1 m around it, so the picture shows 2.4 m and the margin of 0.24 m on each side.
    let image = session
        .render(&spec("top", "#100", "#200"))
        .expect("render");
    let red = extent(&image, is_red).expect("the duct");
    let blue = extent(&image, is_blue).expect("the beam");
    let scale = 300.0 / (2.4 * 1.2);
    let px = |metres: f64| metres * scale;
    let near = |got: u32, want: f64| (f64::from(got) - want).abs() < 4.0;
    assert_eq!(
        (red.0, red.1),
        (0, 299),
        "the duct runs through the picture"
    );
    assert!(near(red.3 - red.2, px(0.4)), "{red:?}");
    assert_eq!(
        (blue.2, blue.3),
        (0, 299),
        "the beam runs through the picture"
    );
    assert!(near(blue.1 - blue.0, px(0.2)), "{blue:?}");
    // The other way round, the colours change places.
    let turned = session
        .render(&spec("top", "#200", "#100"))
        .expect("render");
    assert_eq!(extent(&turned, is_red).map(|e| (e.2, e.3)), Some((0, 299)));
    assert_eq!(extent(&turned, is_blue).map(|e| (e.0, e.1)), Some((0, 299)));
    // Without dimming, the slab hides both from above.
    let hidden = session
        .render(&RenderSpec {
            dim_others: Some(false),
            ..spec("top", "#100", "#200")
        })
        .expect("render");
    assert!(extent(&hidden, is_red).is_none() && extent(&hidden, is_blue).is_none());
}

#[test]
fn two_elements_that_are_apart_are_framed_together() {
    let mut session = site();
    // The covering lies 0.5 m above the beam: seen from the front, both are in the picture.
    let image = session
        .render(&spec("front", "#500", "#200"))
        .expect("render");
    let (red, blue) = (
        extent(&image, is_red).expect("the covering"),
        extent(&image, is_blue).expect("the beam"),
    );
    assert!(red.3 < blue.2, "the covering is above the beam");
    // The duct and the wall are 30 m apart: the gap fits the picture.
    let image = session
        .render(&spec("front", "#100", "#400"))
        .expect("render");
    let (red, blue) = (
        extent(&image, is_red).expect("the duct"),
        extent(&image, is_blue).expect("the wall"),
    );
    assert!(red.1 < blue.0, "{red:?} {blue:?}");
}

#[test]
fn an_element_that_is_drawn_by_its_parts_is_framed_at_the_part_that_clashes() {
    // A curtain wall of three plates; the beam goes through the last one.
    let mut session = model(
        &[
            (200, "IFCPLATE", [0.0, 0.0, 0.0], [5.0, 0.1, 3.0]),
            (300, "IFCPLATE", [50.0, 0.0, 0.0], [5.0, 0.1, 3.0]),
            (400, "IFCBEAM", [52.0, -3.0, 1.0], [0.3, 6.0, 0.3]),
        ],
        "#100=IFCCURTAINWALL('0000000000000000000100',$,'CW',$,$,$,$,$,$);\n\
         #101=IFCRELAGGREGATES('0000000000000000000101',$,$,$,#100,(#200,#300));\n",
    );
    let whole = session
        .render(&spec("top", "#100", "#400"))
        .expect("render");
    let part = session
        .render(&spec("top", "#300", "#400"))
        .expect("render");
    assert!(extent(&whole, is_red).is_some() && extent(&whole, is_blue).is_some());
    assert!(whole == part, "the other plate is far outside the picture");
}

#[test]
fn an_element_and_itself_or_its_own_part_is_drawn_red() {
    let mut session = site();
    let image = session
        .render(&spec("top", "#200", "#200"))
        .expect("render");
    assert!(extent(&image, is_red).is_some());
    assert!(extent(&image, is_blue).is_none());
}

#[test]
fn the_wrong_arguments_are_explained() {
    let mut session = site();
    let mut message = |spec: RenderSpec| match session.render(&spec) {
        Err(CoreError::Invalid(text)) => text,
        other => panic!("{:?}", other.map(|_| ())),
    };
    let both = "give clash, or highlight and focus, not both";
    assert_eq!(
        message(RenderSpec {
            highlight: vec!["#100".into()],
            ..spec("top", "#100", "#200")
        }),
        both
    );
    assert_eq!(
        message(RenderSpec {
            focus: vec!["#100".into()],
            ..spec("top", "#100", "#200")
        }),
        both
    );
    assert_eq!(
        message(spec("top", "#100", "#7777")),
        "element reference '#7777' does not resolve"
    );
    let mut bare = model(
        &[(200, "IFCBEAM", [0.0; 3], [1.0; 3])],
        "#100=IFCWALL('0000000000000000000100',$,'W',$,$,$,$,$,$);\n",
    );
    for (a, b) in [("#100", "#200"), ("#200", "#100")] {
        match bare.render(&spec("top", a, b)) {
            Err(CoreError::Invalid(text)) => assert_eq!(text, "element '#100' has no geometry"),
            other => panic!("{:?}", other.map(|_| ())),
        }
    }
}

#[test]
fn the_tool_takes_exactly_two_references() {
    let mut tools = PlumbTools::new(site());
    let reply = tools.call(
        "render",
        json!({"clash": ["#100", "#200"], "view": "right"}),
    );
    assert!(!reply.is_error);
    match &reply.content[1] {
        Content::Text(text) => assert_eq!(text, "right 800x600, 5 elements, 2 highlighted"),
        other => panic!("{other:?}"),
    }
    for wrong in [
        json!({"clash": ["#100"]}),
        json!({"clash": ["#100", "#200", "#300"]}),
        json!({"clash": "#100"}),
        json!({"clash": [100, 200]}),
        json!({"clash": []}),
    ] {
        let reply = tools.call("render", wrong.clone());
        assert!(reply.is_error, "{wrong}");
        match &reply.content[0] {
            Content::Text(text) => {
                assert!(text.starts_with("invalid render arguments: "), "{text}")
            }
            other => panic!("{other:?}"),
        }
    }
    let render = tools
        .tools()
        .into_iter()
        .find(|t| t.name == "render")
        .unwrap();
    assert!(render.input_schema["properties"]["clash"]["description"].is_string());
    // `null` is the same as leaving it out, and it is not written when it is not there.
    let spec: RenderSpec = serde_json::from_value(json!({"clash": null})).unwrap();
    assert_eq!(spec, RenderSpec::default());
    assert!(serde_json::to_value(&spec).unwrap().get("clash").is_none());
}

#[test]
fn a_room_can_be_framed() {
    let mut session = model(
        &[
            (100, "IFCWALL", [0.0, 0.0, 0.0], [0.2, 5.0, 3.0]),
            (200, "IFCWALL", [90.0, 0.0, 0.0], [0.2, 5.0, 3.0]),
            (300, "IFCSPACE", [0.2, 0.0, 0.0], [4.0, 5.0, 3.0]),
        ],
        "",
    );
    let focus = |r: &str| RenderSpec {
        view: Some("top".into()),
        focus: vec![r.into()],
        ..RenderSpec::default()
    };
    let room = session.render(&focus("#300")).expect("a room has a shape");
    let all = session.render(&RenderSpec {
        view: Some("top".into()),
        ..RenderSpec::default()
    });
    assert!(room != all.expect("render"), "the room is framed");
}
