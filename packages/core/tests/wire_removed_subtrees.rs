use astral_core::wire::children::{removed_descendants, wire_discord_parent, wire_expand_child_edits, wire_reset_child_lists};
use astral_core::wire::format::{BATCH_VERSION, Span, scan};
use astral_core::wire::tag::Op;

fn set_children(bytes: &mut Vec<u8>, parent: i32, children: &[i32]) {
    bytes.push(Op::SetChildren as u8);
    bytes.extend(parent.to_le_bytes());
    bytes.extend((children.len() as u32).to_le_bytes());
    for child in children {
        bytes.extend(child.to_le_bytes());
    }
}

fn remove(bytes: &mut Vec<u8>, removed: &[i32]) {
    bytes.push(Op::Remove as u8);
    bytes.extend((removed.len() as u32).to_le_bytes());
    for id in removed {
        bytes.extend(id.to_le_bytes());
    }
}

fn apply(bytes: &[u8]) {
    let mut spans = vec![Span::default(); 16];
    let mut count = scan(bytes, &mut spans).expect("scan");
    let mut length = 0;
    let expanded = unsafe { wire_expand_child_edits(bytes.as_ptr(), bytes.len(), spans.as_mut_ptr(), &mut count, &mut length) };
    assert!(expanded.is_null());
}

#[test]
fn removing_a_row_forgets_every_node_under_it() {
    wire_reset_child_lists();
    let mut tree = vec![BATCH_VERSION];
    set_children(&mut tree, 1, &[10, 20]);
    set_children(&mut tree, 10, &[11]);
    set_children(&mut tree, 11, &[12, 13]);
    set_children(&mut tree, 20, &[21]);
    apply(&tree);
    assert_eq!(wire_discord_parent(12), 11);

    let mut removal = vec![BATCH_VERSION];
    set_children(&mut removal, 1, &[20]);
    remove(&mut removal, &[10]);
    apply(&removal);

    let mut gone = removed_descendants();
    gone.sort_unstable();
    assert_eq!(gone, vec![11, 12, 13]);
    assert_eq!(wire_discord_parent(12), 0);
    assert_eq!(wire_discord_parent(11), 0);
    assert_eq!(wire_discord_parent(21), 20);

    apply(&[BATCH_VERSION]);
    assert!(removed_descendants().is_empty());
}
