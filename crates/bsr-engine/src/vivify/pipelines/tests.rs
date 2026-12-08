use super::first_use::first_use_samples;
use super::*;

#[test]
fn first_use_sampling() {
    let (f, b) = first_use_samples(10.0, 200.0, &[5.0, 12.3, 150.2, 400.0]);
    assert_eq!(f[0], 10.0);
    assert!(f.windows(2).all(|w| w[0] < w[1]), "sorted, distinct");
    assert!(f.contains(&10.25) && f.contains(&12.0) && f.contains(&70.0) && f.contains(&73.0));
    assert!(
        f.contains(&12.3)
            && f.contains(&12.35)
            && f.contains(&150.2)
            && f.iter().any(|&t| (t - 150.25).abs() < 1e-4)
    );
    assert!(f.iter().all(|&t| (10.0..=200.0).contains(&t)), "{f:?}");
    assert_eq!(b, vec![0.0, 3.0, 5.0, 6.0, 9.0]);
    let (f, b) = first_use_samples(300.0, 210.0, &[]);
    assert_eq!(f, vec![300.0]);
    assert_eq!(b.len(), 100);
    const { assert!(BEFORE_START > 1.0e5) };
    // past 2^26 s an f32 no longer advances by 3 s: the counted steps still end
    let (f, _) = first_use_samples(7.0e7, 7.0e7 + 300.0, &[]);
    assert!(f.len() < 200, "{}", f.len());
}
