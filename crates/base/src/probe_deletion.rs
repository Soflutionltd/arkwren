pub fn probe_deletion() -> std::io::Result<()> {
    std::fs::remove_file("nowhere")
}
