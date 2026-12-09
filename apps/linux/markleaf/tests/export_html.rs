// 导出 HTML 的宿主侧处理:本地图片内联、样式注入、PDF 页数统计。
use std::path::{Path, PathBuf};

use markleaf::export::html::{
    PRINT_BACKGROUNDS_CSS, PRINT_FRIENDLY_CSS, base64_decode, base64_encode, count_pdf_pages, embed_local_images,
    inject_style,
};

static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// 样例目录:pic.png / photo.jpg / chart.svg / notes.txt / images/small.png / 中文.png。
fn fixture() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "markleaf-export-html-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("images")).unwrap();
    std::fs::write(dir.join("pic.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
    std::fs::write(dir.join("photo.jpg"), b"\xff\xd8\xff fake").unwrap();
    std::fs::write(dir.join("chart.svg"), b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    std::fs::write(dir.join("notes.txt"), b"not an image").unwrap();
    std::fs::write(dir.join("images/small.png"), b"small").unwrap();
    std::fs::write(dir.join("中文.png"), "zh".as_bytes()).unwrap();
    dir
}

fn uri(path: &str) -> String {
    format!("markleaf-asset://local/image?path={}", path.replace('/', "%2F"))
}

fn data_uri(dir: &Path, name: &str, mime: &str) -> String {
    format!("data:{mime};base64,{}", base64_encode(&std::fs::read(dir.join(name)).unwrap()))
}

#[test]
fn embeds_kernel_asset_urls_with_absolute_and_relative_paths() {
    let dir = fixture();
    let png = data_uri(&dir, "pic.png", "image/png");
    let small = data_uri(&dir, "images/small.png", "image/png");
    let jpg = data_uri(&dir, "photo.jpg", "image/jpeg");
    let svg = data_uri(&dir, "chart.svg", "image/svg+xml");
    let html = format!(
        "<p>前</p><img src=\"{}\"><img src=\"{}\"><img class=\"x\" src='{}' alt=\"a\"><img src={}>\n<img src=\"{}\"/>",
        uri(dir.join("pic.png").to_str().unwrap()),
        uri("./images/small.png"),
        uri(&format!("{}/photo.jpg", dir.display())),
        uri(&format!("{}/chart.svg", dir.display())),
        "%2Ftmp%2Fno-such.png"
    );
    let embedded = embed_local_images(&html, Some(&dir));
    assert_eq!(embedded.unresolved, 1, "不存在的文件计为未内联");
    let expected = format!(
        "<p>前</p><img src=\"{png}\"><img src=\"{small}\"><img class=\"x\" src='{jpg}' alt=\"a\"><img src={svg}>\n<img src=\"{}\"/>",
        "%2Ftmp%2Fno-such.png"
    );
    assert_eq!(embedded.html, expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn percent_encoded_non_ascii_paths_decode_once() {
    let dir = fixture();
    let html = String::from("<img src=\"markleaf-asset://local/image?path=%E4%B8%AD%E6%96%87.png&v=1\">");
    let embedded = embed_local_images(&html, Some(&dir));
    assert_eq!(embedded.unresolved, 0);
    assert_eq!(embedded.html, format!("<img src=\"{}\">", data_uri(&dir, "中文.png", "image/png")));
    // 没有文档目录时相对路径无处解析:保留原样并计数。
    let relative = "<img src=\"".to_string() + &uri("./images/small.png") + "\">";
    let embedded = embed_local_images(&relative, None);
    assert_eq!(embedded.unresolved, 1);
    assert_eq!(embedded.html, relative);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_embedded_and_unsupported_sources_are_left_alone() {
    let dir = fixture();
    let html = format!(
        "<img src=\"https://example.com/a.png\"><img src=\"data:image/png;base64,AAAA\"><img src=\"blob:x\">\
         <img src=\"file://{}\"><img src=\"{}\"><img src=\"markleaf-asset://local/other?path=x\">\
         <img src=\"\"><img src=\"ftp://host/pic.png\">",
        dir.join("pic.png").display(),
        dir.join("notes.txt").display()
    );
    let embedded = embed_local_images(&html, Some(&dir));
    // notes.txt(非图片)、空地址与不认识的 scheme 计为未内联;远程与内嵌图片不计数。
    assert_eq!(embedded.unresolved, 4, "{}", embedded.html);
    assert!(embedded.html.contains(&format!("<img src=\"{}\">", data_uri(&dir, "pic.png", "image/png"))), "file: URL 也内联");
    assert!(embedded.html.starts_with("<img src=\"https://example.com/a.png\"><img src=\"data:image/png;base64,AAAA\">"));
    assert!(embedded.html.contains("<img src=\"markleaf-asset://local/other?path=x\">"));
    assert!(embedded.html.contains("<img src=\"\">"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_real_img_start_tags_are_rewritten() {
    let dir = fixture();
    let png = data_uri(&dir, "pic.png", "image/png");
    let src = uri(dir.join("pic.png").to_str().unwrap());
    let html = format!(
        "<!-- <img src=\"{src}\"> -->\n\
         <script>\"<img src=\\\"{src}\\\">\"</script>\n\
         <STYLE>.a {{ content: \"<img src='{src}'>\" }}</STYLE>\n\
         <textarea><img src=\"{src}\"></textarea>\n\
         <p>&lt;img src=\"{src}\"&gt; 逃逸的文本</p>\n\
         <IMG alt=\"a > b\" SRC='{src}'></IMG>\n\
         <img loading src=\"{src}\">\n\
         <img src=\"{src}\" src=\"{src}\">\n\
         <img src=\"{src}\" class=\"unterminated",
        src = src
    );
    let embedded = embed_local_images(&html, Some(&dir));
    let lines: Vec<&str> = embedded.html.lines().collect();
    assert!(lines[0].starts_with("<!-- <img src=\"markleaf-asset"), "注释不动");
    assert!(lines[1].contains("<script>\"<img src=\\\"markleaf-asset"), "script 内容不动");
    assert!(lines[2].contains("<STYLE>.a"), "style 内容不动");
    assert!(lines[3].contains("<textarea><img src=\"markleaf-asset"), "textarea 内容不动");
    assert!(lines[4].contains("&lt;img"), "转义文本不动");
    assert_eq!(lines[5], format!("<IMG alt=\"a > b\" SRC='{png}'></IMG>"), "属性名不分大小写,引号里的 > 不截断标签");
    assert_eq!(lines[6], format!("<img loading src=\"{png}\">"), "无值属性不导致死循环");
    assert_eq!(lines[7], format!("<img src=\"{png}\" src=\"{src}\">"), "只改第一个 src");
    assert_eq!(lines[8], format!("<img src=\"{src}\" class=\"unterminated"), "没有 > 的标签原样保留");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn base64_matches_rfc_vectors() {
    for (input, expected) in [
        ("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64_encode(input.as_bytes()), expected);
    }
    assert_eq!(base64_encode(&[0xfb, 0xff]), "+/8=");
    assert_eq!(base64_encode(&[0xfb, 0xff, 0xbf]), "+/+/");
}

#[test]
fn base64_decodes_rfc_vectors_and_round_trips() {
    for (expected, encoded) in [
        ("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64_decode(encoded).as_deref(), Some(expected.as_bytes()), "{encoded:?}");
    }
    assert_eq!(base64_decode("+/8=").as_deref(), Some(&[0xfb, 0xff][..]));
    assert_eq!(base64_decode("+/+/").as_deref(), Some(&[0xfb, 0xff, 0xbf][..]));
    // 往返:内核用 `btoa(String.fromCharCode(bytes))` 编码,输出就是标准 base64。
    let bytes: Vec<u8> = (0..=255u8).chain([0u8, 255, 1, 2]).collect();
    assert_eq!(base64_decode(&base64_encode(&bytes)).as_deref(), Some(bytes.as_slice()));
    // 空串解出空数据;解出多少字节由填充的个数决定。
    assert_eq!(base64_decode(""), Some(Vec::new()));
    assert_eq!(base64_decode("Zg=="), Some(b"f".to_vec()));
    assert_eq!(base64_decode("Zm8="), Some(b"fo".to_vec()));
}

#[test]
fn base64_decoder_rejects_malformed_input() {
    // 长度不是 4 的倍数。
    for odd in ["Z", "Zm9", "Zm9vY", "Zm9vYg", "=", "Zg=", "Zm8"] {
        assert_eq!(base64_decode(odd), None, "{odd:?} 长度不对");
    }
    // 字母表之外、空白、URL 安全变体。
    for bad in ["Zm9v\n", "Zm 9v", "Zm9v-", "Zm_9", "Zm9*", "Zg=\0", "Zg=w"] {
        assert_eq!(base64_decode(bad), None, "{bad:?} 应判非法");
    }
    // 填充不在末尾、中间夹着填充、三个以上的填充。
    for bad in ["=Zg=", "Z=g=", "Zm==Zg==", "Zm9v====", "====Zg==", "====", "Z===", "Zm==="] {
        assert_eq!(base64_decode(bad), None, "{bad:?} 应判非法");
    }
}

#[test]
fn inject_style_targets_head_case_insensitively() {
    let css = "a{}";
    assert_eq!(inject_style("<html><HEAD></HEAD><body></body></html>", css), "<html><HEAD><style>\na{}\n</style>\n</HEAD><body></body></html>");
    assert_eq!(inject_style("<p>无 head</p>", css), "<style>\na{}\n</style>\n<p>无 head</p>");
    assert!(PRINT_FRIENDLY_CSS.contains("--bg-primary: #FFFFFF"));
    assert!(PRINT_BACKGROUNDS_CSS.contains("print-color-adjust: exact"));
}

#[test]
fn count_pdf_pages_ignores_pages_and_parent_nodes() {
    let pdf = b"%PDF-1.7\n1 0 obj\n<</Type /Pages /Count 2 /Kids [4 0 R 7 0 R]>>\nendobj\n\
               4 0 obj\n<</Type /Page\n/Parent 1 0 R>>\nendobj\n\
               7 0 obj\n<</Type/Page/Parent 1 0 R>>\nendobj\n\
               9 0 obj\n<</Type /Pages>>\nendobj\n<</Type /Pagelet>>";
    assert_eq!(count_pdf_pages(pdf), 2);
    assert_eq!(count_pdf_pages(b"%PDF-1.7\n<</Type /Font>>"), 0);
    assert_eq!(count_pdf_pages(b""), 0);
    assert_eq!(count_pdf_pages(b"/Type /Pages"), 0, "结尾处的 /Pages 不算页");
    assert_eq!(count_pdf_pages(b"/Type/Page/Parent 1 0 R"), 1, "紧跟斜杠的 Page 对象");
}
