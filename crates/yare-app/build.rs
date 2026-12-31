fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let icon_path = std::path::Path::new("../../packaging/windows/icon.ico");
        if icon_path.exists() {
            res.set_icon(icon_path.to_str().unwrap());
        }
        res.set("ProductName", "yare");
        res.set("FileDescription", "yare Remote Code Editor");
        res.set("LegalCopyright", "MIT License");
        if let Err(err) = res.compile() {
            println!("cargo:warning=failed to compile Windows resources: {err}");
        }
    }
}
