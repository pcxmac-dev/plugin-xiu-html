//! The list the 0.1 fixtures hold: every item, every enum's every variant, every optional
//! part both present and absent. Its numbers are exact in `f32`, so the JSON is stable.
//!
//! Frozen with the fixtures: a later minor version may only fill in the tables it appends
//! (with their defaults), never change what is here.

use lhtml_display_list::{
    BorderStyle, Color, DisplayItem, DisplayList, Fingerprint, FontDescriptor, FontIndex, FontSource, FontStyle,
    FontSynthesis, FontVariation, FormatVersion, Glyph, ImageDescriptor, ImageIndex, ImageRendering, Point, Radii,
    Rect, Sides, Size, TextRun,
};

fn radii() -> Radii {
    Radii {
        top_left: Size {
            width: 4.0,
            height: 2.0,
        },
        top_right: Size {
            width: 8.0,
            height: 8.0,
        },
        bottom_right: Size {
            width: 0.0,
            height: 0.0,
        },
        bottom_left: Size {
            width: 1.5,
            height: 0.25,
        },
    }
}

fn border(rect: Rect, styles: [BorderStyle; 4], radii: Option<Radii>) -> DisplayItem {
    DisplayItem::Border {
        rect,
        widths: Sides {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 0.5,
        },
        styles: Sides {
            top: styles[0],
            right: styles[1],
            bottom: styles[2],
            left: styles[3],
        },
        colors: Sides {
            top: Color::rgba(255, 0, 0, 255),
            right: Color::rgba(0, 255, 0, 128),
            bottom: Color::rgba(0, 0, 255, 0),
            left: Color::BLACK,
        },
        radii,
    }
}

fn run(font: u32, size: f32, origin: Point, text: &str, glyphs: &[(u32, f32, f32)], clusters: &[u32]) -> DisplayItem {
    DisplayItem::Text(TextRun {
        font: FontIndex(font),
        size,
        color: Color::rgba(0x11, 0x22, 0x33, 0xff),
        origin,
        glyphs: glyphs.iter().map(|&(id, x, y)| Glyph { id, x, y }).collect(),
        text: text.to_string(),
        clusters: clusters.to_vec(),
    })
}

pub fn every_item() -> DisplayList {
    let fonts = vec![
        FontDescriptor {
            family: "Bahnschrift".into(),
            postscript_name: "Bahnschrift".into(),
            weight: 400,
            style: FontStyle::Normal,
            stretch: 100.0,
            face_index: 0,
            fingerprint: Fingerprint::of(b"a variable font file"),
            source: FontSource::Local,
            variations: vec![
                FontVariation {
                    tag: "wght".into(),
                    value: 700.0,
                },
                FontVariation {
                    tag: "wdth".into(),
                    value: 87.5,
                },
            ],
            synthesis: FontSynthesis::default(),
        },
        FontDescriptor {
            family: "Web Font".into(),
            postscript_name: "WebFont-Italic".into(),
            weight: 300,
            style: FontStyle::Italic,
            stretch: 75.0,
            face_index: 2,
            fingerprint: Fingerprint::of(b"a web font"),
            source: FontSource::Data,
            variations: Vec::new(),
            synthesis: FontSynthesis {
                bold: true,
                oblique_degrees: 0.0,
            },
        },
        FontDescriptor {
            family: "Liminal Fixed".into(),
            postscript_name: "LiminalFixed".into(),
            weight: 1000,
            style: FontStyle::Oblique,
            stretch: 200.0,
            face_index: 0,
            fingerprint: Fingerprint::of(b"liminal fixed face: 1em squares, ascent 0.8em, version 1"),
            source: FontSource::Builtin("fixed".into()),
            variations: Vec::new(),
            synthesis: FontSynthesis {
                bold: true,
                oblique_degrees: -14.0,
            },
        },
    ];
    let images = vec![
        ImageDescriptor {
            url: "file:///site/a.png".into(),
            media_type: Some("image/png".into()),
            width: 3,
            height: 2,
            fingerprint: Some(Fingerprint::of(b"a png")),
        },
        ImageDescriptor {
            url: "data:image/gif;base64,R0lGODlhAQABAAAAACw=".into(),
            media_type: None,
            width: 0,
            height: 4294967295,
            fingerprint: None,
        },
    ];
    let items = vec![
        DisplayItem::PushStackingContext {
            z_index: 0,
            opacity: 1.0,
        },
        DisplayItem::Rect {
            rect: Rect::new(0.0, 0.0, 800.0, 1200.0),
            color: Color::rgba(0xee, 0xee, 0xee, 0xff),
            radii: None,
        },
        DisplayItem::Rect {
            rect: Rect::new(-8.5, 16.25, 0.0, 33554432.0),
            color: Color::TRANSPARENT,
            radii: Some(radii()),
        },
        border(
            Rect::new(10.0, 20.0, 100.0, 50.0),
            [
                BorderStyle::None,
                BorderStyle::Hidden,
                BorderStyle::Dotted,
                BorderStyle::Dashed,
            ],
            None,
        ),
        border(
            Rect::new(10.0, 80.0, 100.0, 50.0),
            [
                BorderStyle::Solid,
                BorderStyle::Double,
                BorderStyle::Groove,
                BorderStyle::Ridge,
            ],
            Some(radii()),
        ),
        border(
            Rect::new(10.0, 140.0, 100.0, 50.0),
            [
                BorderStyle::Inset,
                BorderStyle::Outset,
                BorderStyle::Solid,
                BorderStyle::Solid,
            ],
            None,
        ),
        DisplayItem::PushClip {
            rect: Rect::new(0.0, 0.0, 400.0, 300.0),
            radii: None,
        },
        run(
            0,
            16.0,
            Point { x: 10.0, y: 212.75 },
            "hi",
            &[(75, 0.0, 0.0), (76, 9.5, 0.0)],
            &[0, 1],
        ),
        DisplayItem::PopClip,
        DisplayItem::PushTransform {
            matrix: [2.0, 0.0, 0.0, 0.5, -10.0, 1024.0],
        },
        DisplayItem::Image {
            image: ImageIndex(0),
            rect: Rect::new(0.0, 0.0, 30.0, 20.0),
            rendering: ImageRendering::Auto,
        },
        DisplayItem::Image {
            image: ImageIndex(0),
            rect: Rect::new(30.0, 0.0, 30.0, 20.0),
            rendering: ImageRendering::Smooth,
        },
        DisplayItem::Image {
            image: ImageIndex(1),
            rect: Rect::new(60.0, 0.0, 30.0, 20.0),
            rendering: ImageRendering::CrispEdges,
        },
        DisplayItem::Image {
            image: ImageIndex(1),
            rect: Rect::new(90.0, 0.0, 30.0, 20.0),
            rendering: ImageRendering::Pixelated,
        },
        DisplayItem::PopTransform,
        DisplayItem::PushClip {
            rect: Rect::new(5.0, 5.0, 200.0, 100.0),
            radii: Some(radii()),
        },
        run(
            1,
            24.5,
            Point { x: 0.0, y: 400.0 },
            "\u{e9}t\u{e9}",
            &[(201, 0.0, 0.0), (85, 12.0, -1.5), (201, 18.0, 0.0)],
            &[0, 2, 3],
        ),
        DisplayItem::PopClip,
        DisplayItem::PushStackingContext {
            z_index: -1,
            opacity: 0.5,
        },
        run(
            2,
            10_000.0,
            Point { x: 0.0, y: 9000.0 },
            "\u{5d0}\u{5d1}",
            &[(1489, 0.0, 0.0), (1488, 10000.0, 0.0)],
            &[2, 0],
        ),
        DisplayItem::PopStackingContext,
        DisplayItem::PopStackingContext,
    ];
    DisplayList {
        version: FormatVersion { major: 0, minor: 1 },
        viewport: Size {
            width: 800.0,
            height: 600.0,
        },
        size: Size {
            width: 800.0,
            height: 12000.0,
        },
        background: Color::rgba(0x12, 0x34, 0x56, 0x78),
        fonts,
        images,
        items,
        accessibility: Vec::new(),
    }
}
