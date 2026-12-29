fn main() {
    romgi::capture::render(std::path::Path::new("captures")).expect("render");
    romgi::capture::check_routes(Some(std::path::Path::new("captures")));
}
