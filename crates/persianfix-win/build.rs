fn main() {
    // Version + company metadata, so the shipped service does not look like an anonymous
    // executable in Task Manager, in the installer listing, or to SmartScreen.
    //
    // `manifest_required` rather than dropping the result: silently skipping the resource
    // is exactly the failure that would ship unsigned-looking binaries and get them
    // flagged, and the earlier version of this file ignored the result outright.
    #[cfg(windows)]
    {
        embed_resource::compile("version.rc", embed_resource::NONE)
            .manifest_required()
            .expect("version.rc must compile into the service binary");
    }
}
