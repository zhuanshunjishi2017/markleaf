// 长图的纯逻辑:分片文件命名与像素格式转换。
use std::path::{Path, PathBuf};

use markleaf::export::image::{slice_path, to_straight_rgba};
use markleaf::export::options::ImageFormat;
use markleaf::export::slice_heights;

#[test]
fn slice_names_follow_macos_single_vs_numbered() {
    let base = Path::new("/tmp/out/笔记.v2");
    assert_eq!(slice_path(base, ImageFormat::Png, 1, 0), PathBuf::from("/tmp/out/笔记.v2.png"));
    assert_eq!(slice_path(base, ImageFormat::Jpg, 1, 0), PathBuf::from("/tmp/out/笔记.v2.jpg"));
    assert_eq!(slice_path(base, ImageFormat::Png, 3, 0), PathBuf::from("/tmp/out/笔记.v2-01.png"));
    assert_eq!(slice_path(base, ImageFormat::Png, 3, 2), PathBuf::from("/tmp/out/笔记.v2-03.png"));
    assert_eq!(slice_path(Path::new("notes"), ImageFormat::Png, 2, 1), PathBuf::from("./notes-02.png"));
}

#[test]
fn slice_heights_cover_the_whole_height_without_exceeding_the_limit() {
    assert_eq!(slice_heights(12000, 5000), vec![5000, 5000, 2000]);
    assert_eq!(slice_heights(30000, 30000), vec![30000]);
    assert_eq!(slice_heights(30001, 30000), vec![30000, 1]);
}

#[test]
fn straight_rgba_swaps_bgra_and_unpremultiplies() {
    // BGRA 预乘:半透明的纯红。
    let bgra = vec![0, 0, 128, 128];
    assert_eq!(to_straight_rgba(&bgra, true, true), vec![255, 0, 0, 128]);
    // RGBA 直通原样返回。
    let rgba = vec![10, 20, 30, 255];
    assert_eq!(to_straight_rgba(&rgba, false, false), rgba);
    // 全透明像素的 RGB 保持 0,不做除法。
    assert_eq!(to_straight_rgba(&[0, 0, 0, 0], true, true), vec![0, 0, 0, 0]);
}
