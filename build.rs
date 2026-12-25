fn main() {
    #[cfg(target_os = "windows")]
    {
        let ico = std::path::Path::new("assets/mica.ico");
        if ico.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/mica.ico");
            // Gracefully continue if rc.exe isn't available in the environment.
            let _ = res.compile();
        }
    }
}
