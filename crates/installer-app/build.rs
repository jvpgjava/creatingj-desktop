fn main() {
    println!("cargo:rerun-if-changed=../../assets/creatingj-installer.ico");
    println!("cargo:rerun-if-changed=../../assets/creatingj-installer.png");
    println!("cargo:rerun-if-changed=../../assets/creatingj-ide.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/creatingj-installer.ico");
        res.set("ProductName", "CreatingJ Studio Setup");
        res.set("FileDescription", "Instalador Oficial do CreatingJ Studio");
        res.set("CompanyName", "CreatingJ");
        res.set("LegalCopyright", "CreatingJ");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Falha ao embutir icone Windows no instalador: {err}");
        }
    }
}
