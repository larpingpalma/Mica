fn main() {
    #[cfg(target_os = "windows")]
    {
        let ico = std::path::Path::new("assets/mica.ico");
        if ico.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/mica.ico");
            // Windows shows this as the name of the program, e.g. in Task Manager.
            res.set("FileDescription", "Mica");
            res.set("ProductName", "Mica");
            // Gracefully continue if rc.exe isn't available in the environment.
            let _ = res.compile();
        }
    }
}
