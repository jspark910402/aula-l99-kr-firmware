fn main() {
    println!("cargo:rerun-if-changed=res");
    winresource::WindowsResource::new()
        .set_icon_with_id("res/app.ico", "1")
        .set_manifest_file("res/app.manifest")
        .set("ProductName", "L99 KR Firmware With RUST")
        .set("FileDescription", "L99 KR Firmware With RUST")
        .compile()
        .expect("Windows 리소스 컴파일 실패");
}
