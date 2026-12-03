//! 重複・親子関係の拒否。

use super::*;

pub(super) fn overlaps(items: &[&str]) -> bool {
    let paths: Vec<PathBuf> = items.iter().map(PathBuf::from).collect();
    reject_overlapping(&paths).is_err()
}
#[test]
fn rejects_duplicates_and_nesting_like_within() {
    assert!(overlaps(&[r"C:\x\a", r"c:/X/A"]));
    assert!(overlaps(&[r"C:\x", r"C:\x\a\b"]));
    assert!(overlaps(&[r"C:\x\a\b", r"C:\X"]));
    assert!(overlaps(&[r"\\srv\share", r"\\srv\share\d"]));
    assert!(!overlaps(&[r"C:\x\a", r"C:\x\a b"]));
    assert!(!overlaps(&[r"C:\x\a", r"C:\x\b", r"D:\x\a"]));
    assert!(!overlaps(&[r"C:\x\a"]));
}
/// 高速化した比較が、従来の`path::within`による双方向の判定と全組で一致することを確かめる。
#[test]
fn agrees_with_within_for_every_pair() {
    let samples = [
        r"C:\x\a",
        r"c:/X/A",
        r"C:\x\a b",
        r"C:\x\a\b",
        r"C:\x\a\",
        r"C:\x",
        r"C:\",
        r"C:",
        r"\\srv\share",
        r"\\srv\share\d",
        r"\\?\C:\x\a",
        r"C:\ÄÖ\a",
        r"c:\äö",
        r"D:\x\a",
    ];
    for a in samples {
        for b in samples {
            let (pa, pb) = (Path::new(a), Path::new(b));
            assert_eq!(
                overlaps(&[a, b]),
                path::within(pa, pb) || path::within(pb, pa),
                "{a} vs {b}"
            );
        }
    }
}
#[test]
fn handles_a_large_disjoint_list() {
    let items: Vec<String> = (0..4096).map(|i| format!(r"C:\fixture\f{i}.txt")).collect();
    let refs: Vec<&str> = items.iter().map(String::as_str).collect();
    assert!(!overlaps(&refs));
}
