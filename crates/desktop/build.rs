fn main() {
    #[cfg(all(windows, feature = "desktop"))]
    {
        let icon = "../../packaging/windows/lupaframe.ico";
        println!("cargo:rerun-if-changed={icon}");
        winresource::WindowsResource::new()
            .set_icon(icon)
            .set("ProductName", "LupaFrame")
            .set("FileDescription", "LupaFrame desktop preview")
            .compile()
            .expect("compile the LupaFrame Windows icon and version resource");
    }
}
