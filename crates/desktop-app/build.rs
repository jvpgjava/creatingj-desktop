fn main() {
    println!("cargo:rerun-if-changed=../../assets/creatingj-ide.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/creatingj-ide.ico");
        res.set("ProductName", "CreatingJ Studio");
        res.set("FileDescription", "CreatingJ Studio — IDE Nativa");
        res.set("CompanyName", "CreatingJ");
        res.set("LegalCopyright", "CreatingJ");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Falha ao embutir icone Windows em creatingj-studio: {err}");
        }
    }
}
