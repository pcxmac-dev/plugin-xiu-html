use super::*;

#[test]
fn table_auto_width_sums_shared_columns_and_stretches_short_cells() {
    let html = "<!doctype html><body style='margin:0'>\
        <div id=t style='display:table'>\
        <div style='display:table-row'><div id=dirty style='display:table-cell;width:14px;height:10px'></div>\
        <div id=b style='display:table-cell;width:20px;height:7px'></div></div>\
        <div style='display:table-row'><div style='display:table-cell;width:25px;height:30px'></div>\
        <div id=d style='display:table-cell;width:12px;height:9px'></div></div></div>";
    let laid = lay_out(html);
    assert_eq!(by_id(&laid, "t"), Rect::new(0., 0., 45., 40.));
    assert_eq!(by_id(&laid, "b"), Rect::new(25., 0., 20., 10.));
    assert_eq!(by_id(&laid, "d"), Rect::new(25., 10., 20., 30.));
    compare_relayout(html, "display:table-cell;width:40px;height:20px");
}

#[test]
fn fixed_table_allocates_columns_and_shares_extra_height() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div style='display:inline-table;vertical-align:top;table-layout:fixed;width:100px;height:80px'>\
         <div id=group style='display:table-column-group'>\
         <div id=col style='display:table-column;width:30px'></div><div style='display:table-column'></div></div>\
         <div id=head style='display:table-header-group;height:20px'>\
         <div style='display:table-row'><div style='display:table-cell'></div><div style='display:table-cell'></div></div></div>\
         <div style='display:table-row;height:10px'><div style='display:table-cell'></div><div id=b style='display:table-cell;width:200px'></div></div></div>",
    );
    assert_eq!(by_id(&laid, "group"), Rect::new(0., 0., 100., 80.));
    assert_eq!(by_id(&laid, "col"), Rect::new(0., 0., 30., 80.));
    assert_eq!(by_id(&laid, "head"), Rect::new(0., 0., 100., 45.));
    assert_eq!(by_id(&laid, "b"), Rect::new(30., 45., 70., 35.));
}

#[test]
fn collapsed_table_centers_group_edges_on_the_grid() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div id=t style='display:table;border-collapse:collapse;table-layout:fixed;width:100px;padding:9px'>\
         <div style='display:table-row-group;border:4px solid green'>\
         <div style='display:table-row'><div id=a style='display:table-cell;height:48px'></div><div style='display:table-cell;height:48px'></div></div>\
         <div style='display:table-row'><div style='display:table-cell;height:48px'></div><div id=d style='display:table-cell;height:48px'></div></div></div></div>",
    );
    assert_eq!(by_id(&laid, "t"), Rect::new(0., 0., 104., 104.));
    assert_eq!(by_id(&laid, "a"), Rect::new(0., 0., 52., 52.));
    assert_eq!(by_id(&laid, "d"), Rect::new(52., 52., 52., 52.));
}

#[test]
fn collapsed_table_resolves_hidden_and_adjacent_borders() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <table id=t style='border-collapse:collapse'><colgroup style='border-left:hidden'></colgroup>\
         <tbody><tr style='border-top:hidden'><td id=a style='padding:0;width:20px;height:15px;border:4px solid green'></td>\
         <td id=b style='padding:0;width:20px;height:15px;border-left:6px solid blue'></td></tr></tbody></table>",
    );
    // The winning 6px border occupies 3px of each track.
    assert_eq!(by_id(&laid, "t"), Rect::new(0., 0., 46., 19.));
    assert_eq!(by_id(&laid, "a"), Rect::new(0., 0., 26., 19.));
    assert_eq!(by_id(&laid, "b"), Rect::new(20., 0., 26., 17.));
}

#[test]
fn collapsed_table_uses_the_winning_box_color() {
    let laid = lay_out(
        "<!doctype html><table style='border-collapse:collapse;border:4px solid red'>\
         <tr style='color:green;border:4px solid'>\
         <td style='color:blue;border-top:4px solid'></td></tr></table>",
    );
    let mut stack = vec![laid.tree.root.as_ref().unwrap()];
    while let Some(fragment) = stack.pop() {
        let s = &fragment.style;
        if s.display == lhtml_css::properties::Display::TableCell {
            assert_eq!(
                s.resolve_color(s.border_top_color),
                lhtml_css::Rgba::from_rgb_u32(0x0000ff)
            );
            assert_eq!(
                s.resolve_color(s.border_left_color),
                lhtml_css::Rgba::from_rgb_u32(0x008000)
            );
            return;
        }
        stack.extend(fragment.children.iter().filter_map(|child| match child {
            Fragment::Box(b) => Some(b),
            _ => None,
        }));
    }
    panic!("missing table cell");
}

#[test]
fn table_budget_counts_groups_and_only_real_cells() {
    let html = "<!doctype html><table><colgroup></colgroup><tbody><tr><td></td><td></td></tr></tbody></table>";
    assert_eq!(limited_layout(html, 8, 8, 0), (8, false));
    assert_eq!(limited_layout(html, 8, 7, 0), (3, true));
    let sparse = format!(
        "<!doctype html><table><tbody><tr>{}</tr>{}</tbody></table>",
        "<td></td>".repeat(128),
        "<tr><td></td></tr>".repeat(128)
    );
    // html, body, table, tbody, 129 rows and 256 real cells.
    assert_eq!(limited_layout(&sparse, 8, 389, 0), (389, false));
}
