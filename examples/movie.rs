fn main() {
    romgi::capture::reel(std::env::args().nth(1).as_deref() == Some("upper"))
        .expect("capture failed");
}
