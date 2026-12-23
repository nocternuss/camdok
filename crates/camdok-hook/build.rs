fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut resources = winresource::WindowsResource::new();
    // The DLL is loaded into other programs: complete publisher details, as
    // on camdok.exe, are what antivirus heuristics expect (issue #82), and
    // code signing checks that every signed file names the same product.
    resources.set("ProductName", "Camdok");
    resources.set("FileDescription", "Camdok genie minimize hook");
    resources.set("CompanyName", "Camdok");
    resources.set("LegalCopyright", "Copyright (c) 2026 Muelle contributors");
    resources.set("OriginalFilename", "camdok_hook.dll");
    resources.set("InternalName", "camdok_hook");
    if let Err(error) = resources.compile() {
        println!("cargo:warning=no se pudieron incrustar los recursos: {error}");
    }
}
