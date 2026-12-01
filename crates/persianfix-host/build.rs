fn main() {
    // See crates/persianfix-win/build.rs: same reason, and `manifest_required` so a
    // skipped resource stops being silent.
    #[cfg(windows)]
    {
        embed_resource::compile("version.rc", embed_resource::NONE)
            .manifest_required()
            .expect("version.rc must compile into the host binary");
    }
}
