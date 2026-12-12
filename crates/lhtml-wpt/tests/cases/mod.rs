use std::path::Path;

use lhtml_wpt::run::{Rasterizer, Runner};

pub fn exercise(root: &Path, rasterizer: &mut impl Rasterizer, gpu: bool) {
    let mut runner = Runner::new(root, rasterizer);
    let missing_image = if gpu { "drawer:missing_image=1" } else { "image-format" };
    for (id, status, reason) in [
        ("exact-match.html", "pass", "-"),
        ("mismatch-different.html", "pass", "-"),
        ("mismatch-equal.html", "fail", "fail:!=/reference/white.html"),
        ("any-match.html", "pass", "-"),
        ("all-mismatches.html", "fail", "fail:!=/reference/nested.html"),
        ("ref-keyed-fuzzy.html", "pass", "-"),
        ("no-fuzzy.html", "fail", "fail:==/reference/white.html"),
        ("positive-lower-bounds.html", "fail", "fail:==/reference/white.html"),
        ("luminance-mask.html", "pass", "-"),
        ("ignore-reference-links.html", "pass", "-"),
        ("missing-stylesheet.html", "error", "missing-asset:/absent.css"),
        ("server-resource.html", "harness", "harness:wpt-serve"),
        ("name-gate.sub.html", "harness", "harness:wpt-serve"),
        ("non-solid-border.html", "unsupported", "border-style:dotted"),
        ("transparent-canvas.html", "pass", "-"),
        ("below-viewport.html", "pass", "-"),
        ("ineligible-cdata.xht", "unsupported", "xhtml-needs-xml-parser:cdata"),
        ("removable-style-cdata.xht", "pass", "-"),
        (
            "implied-tbody.xht",
            "unsupported",
            "xhtml-needs-xml-parser:tree-differs",
        ),
        ("eligible-xht.xht", "pass", "-"),
        ("script.html", "harness", "harness:script"),
        ("wait.html", "harness", "harness:reftest-wait"),
        (
            "reference-error-beats-script.html",
            "error",
            "missing-asset:/absent.css",
        ),
        ("drawer-missing-image.html", "unsupported", missing_image),
        ("optional.optional.html", "pass", "-"),
        ("needs-print.html", "unsupported", "flag:paged"),
        ("custom-dpi.html", "unsupported", "dpi"),
    ] {
        let row = runner.run(&format!("/{id}")).unwrap().row;
        assert_eq!((row.status.as_str(), row.reason.as_str()), (status, reason), "{id}");
        match id {
            "exact-match.html" | "transparent-canvas.html" => assert_eq!(row.tags, "optional"),
            "ref-keyed-fuzzy.html" => assert_eq!((row.max, row.pixels), (2, 2)),
            "eligible-xht.xht" => assert_eq!(row.mode, "xht-as-html"),
            "removable-style-cdata.xht" => assert_eq!(row.mode, "xht-as-html+cdata"),
            "optional.optional.html" => assert_eq!(row.tags, "assumption:ahem-glyphs,optional"),
            _ => {}
        }
    }
}
