use super::*;

#[test]
fn particle_slot_options() {
    assert_eq!(slot_options(Some(4), &[9, 4, 9, 11]), vec![4, 9, 11]);
    assert_eq!(slot_options(None, &[7]), vec![7]);
    assert_eq!(slot_options(Some(3), &[]), vec![3]);
    assert!(slot_options(None, &[]).is_empty());
}
