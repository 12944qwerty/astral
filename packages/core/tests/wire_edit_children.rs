use astral_core::wire::format::{BATCH_VERSION, Span, edited_children, edited_parent_of, scan};
use astral_core::wire::tag::Op;

fn edit_children_batch(parent: i32, added: &[i32]) -> Vec<u8> {
    let mut bytes = vec![BATCH_VERSION, Op::EditChildren as u8];
    bytes.extend(parent.to_le_bytes());
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend((added.len() as u32).to_le_bytes());
    for id in added {
        bytes.extend(id.to_le_bytes());
    }
    bytes
}

#[test]
fn finds_parents_of_children_added_by_edit_children() {
    let bytes = edit_children_batch(943, &[1200, 1201]);
    let mut spans = [Span::default(); 4];
    let count = scan(&bytes, &mut spans).expect("scan");
    assert_eq!(edited_children(&bytes, &spans[0]), vec![1200, 1201]);
    let parent = edited_parent_of(bytes.as_ptr(), spans.as_ptr(), count, 1201);
    assert_eq!(parent, 943);
    assert_eq!(edited_parent_of(bytes.as_ptr(), spans.as_ptr(), count, 5), 0);
}
