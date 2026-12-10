fn main() {
    println!("cargo:rerun-if-env-changed=RACES_V2_ROLE");
    #[cfg(windows)]
    {
        use std::io::Write;
        let mut res = winres::WindowsResource::new();
        let technician=std::env::var("RACES_V2_ROLE").ok().as_deref()==Some("technician");
        let name=if technician {"RACES Técnico"} else {"RACES Suporte"};
        res.set("ProductName", name)
            .set("FileDescription", name)
            .set("CompanyName", "RACES")
            .set("OriginalFilename", if technician {"RacesTecnico.exe"} else {"RacesSuporte.exe"})
            .set_icon("../../res/icon.ico")
            .set_language(winapi::um::winnt::MAKELANGID(
                winapi::um::winnt::LANG_ENGLISH,
                winapi::um::winnt::SUBLANG_ENGLISH_US,
            ))
            .set_manifest_file("../../res/manifest.xml");
        match res.compile() {
            Err(e) => {
                write!(std::io::stderr(), "{}", e).unwrap();
                std::process::exit(1);
            }
            Ok(_) => {}
        }
    }
}
