fn main() {
    // See crates/persianfix-win/build.rs.
    #[cfg(windows)]
    {
        embed_resource::compile("version.rc", embed_resource::NONE)
            .manifest_required()
            .expect("version.rc must compile into the cli binary");
    }
}
